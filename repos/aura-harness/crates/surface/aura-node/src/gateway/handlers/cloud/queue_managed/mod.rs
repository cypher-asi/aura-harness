//! Loopback control of a managed runner. Only `stage` can populate the
//! slot, and no runner spec survives a new node process.

use super::queue::{PageQuery, MAX_DRAIN_SECS, MAX_FINISHED};
use super::*;
use aura_exec_merge_queue::lease::LeaseRecord;
use aura_exec_merge_queue::runner::{DrainRequest, EnqueueRequest, QueueRunner, RunnerApi};
use axum::extract::ConnectInfo;
use serde::Serialize;
use serde_json::Value;
use std::net::SocketAddr;

mod stage;

#[derive(Clone)]
pub(in crate::gateway) enum ManagedMode {
    Ordinary,
    // A broken deployment must not fall back to normal starts or recovery.
    Invalid,
    Managed(Arc<ManagedRunner>),
}

#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub(in crate::gateway) struct ManagedRunner {
    name: String,
    instance_id: String,
    repository: String,
    repository_id: u64,
    target: String,
    build: String,
    #[serde(skip_deserializing)]
    process_id: String,
    // Process-local proof only. A different node must not adopt a checkout.
    #[serde(skip)]
    staged: std::sync::OnceLock<blake3::Hash>,
}

impl ManagedMode {
    pub(in crate::gateway) fn from_env() -> Self {
        match std::env::var("AURA_MANAGED_RUNNER") {
            Err(std::env::VarError::NotPresent) => Self::Ordinary,
            Ok(raw) => Self::parse(&raw),
            Err(_) => Self::Invalid,
        }
    }

    pub(super) fn parse(raw: &str) -> Self {
        let Ok(mut runner) = serde_json::from_str::<ManagedRunner>(raw) else {
            tracing::error!("Invalid AURA_MANAGED_RUNNER; queue disabled");
            return Self::Invalid;
        };
        if !raw.trim_start().starts_with('{')
            || runner.repository_id == 0
            || runner.name.contains([':', ' '])
            || [
                &runner.name,
                &runner.instance_id,
                &runner.repository,
                &runner.target,
                &runner.build,
            ]
            .iter()
            .any(|s| s.trim().is_empty() || s.contains(char::is_control))
        {
            tracing::error!("Invalid managed runner identity; queue disabled");
            return Self::Invalid;
        }
        runner.process_id = format!(
            "{}{}",
            uuid::Uuid::new_v4().simple(),
            uuid::Uuid::new_v4().simple()
        );
        Self::Managed(Arc::new(runner))
    }

    pub(in crate::gateway) fn is_ordinary(&self) -> bool {
        matches!(self, Self::Ordinary)
    }
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(in crate::gateway) struct ManagedRequest {
    action: String,
    process_id: Option<String>,
    epoch: Option<u64>,
    #[serde(default)]
    body: Value,
}

#[derive(Serialize)]
struct Envelope<'a> {
    #[serde(flatten)]
    identity: &'a ManagedRunner,
    lease: Option<LeaseRecord>,
    result: Value,
}

fn conflict(message: &str) -> (StatusCode, String) {
    (StatusCode::CONFLICT, message.into())
}

fn internal(error: impl std::fmt::Display) -> (StatusCode, String) {
    tracing::warn!(%error, "Managed runner operation failed");
    (
        StatusCode::INTERNAL_SERVER_ERROR,
        "runner operation failed".into(),
    )
}

fn decode<T: serde::de::DeserializeOwned>(body: Value) -> ApiResult<T> {
    serde_json::from_value(body).map_err(|_| bad("invalid managed action body"))
}

fn encode(value: impl Serialize) -> ApiResult<Value> {
    serde_json::to_value(value).map_err(internal)
}

pub(in crate::gateway) async fn queue_managed_handler(
    State(state): State<RouterState>,
    ConnectInfo(peer): ConnectInfo<SocketAddr>,
    Json(request): Json<ManagedRequest>,
) -> ApiResult<Json<Value>> {
    let ManagedMode::Managed(identity) = &state.managed_runner else {
        return Err((StatusCode::NOT_FOUND, "not a managed runner".into()));
    };
    if !peer.ip().is_loopback() {
        return Err((StatusCode::FORBIDDEN, "loopback only".into()));
    }
    if (request.action != "probe" || request.process_id.is_some())
        && request.process_id.as_deref() != Some(identity.process_id.as_str())
    {
        return Err(conflict("managed runner process changed"));
    }
    // Pin, operate and release under the same lock. Neither a release
    // nor a new stage can replace the runner under an in-flight action.
    let slot = Arc::clone(&state.queue).lock_owned().await;
    let (lease, result) = match request.action.as_str() {
        "probe" => match slot.as_ref() {
            None => (None, Value::Null),
            Some(runner) => match runner.confirmed_lease().await.map_err(internal)? {
                Some(lease) => (Some(lease), encode(runner.page(0).await)?),
                // A standby is not an incumbent. A repeated prepare can only
                // recover its exact stage under the live predecessor lease.
                None => (None, Value::Null),
            },
        },
        "stage" => {
            let epoch = request.epoch.ok_or_else(|| bad("missing lease epoch"))?;
            let page = stage::stage(slot, identity, epoch, decode(request.body)?).await?;
            (None, encode(page)?)
        }
        _ => with_lease(slot, request).await?,
    };
    encode(Envelope {
        identity,
        lease,
        result,
    })
    .map(Json)
}

async fn with_lease(
    mut slot: tokio::sync::OwnedMutexGuard<Option<Arc<QueueRunner>>>,
    request: ManagedRequest,
) -> ApiResult<(Option<LeaseRecord>, Value)> {
    let epoch = request.epoch.ok_or_else(|| bad("missing lease epoch"))?;
    let runner = slot.clone().ok_or_else(|| conflict("no staged runner"))?;
    if request.action == "page" {
        runner.wake_for_transfer(epoch).await;
    }
    let lease = runner
        .confirmed_lease()
        .await
        .map_err(internal)?
        .filter(|lease| lease.epoch == epoch && lease.owner == runner.spec().owner)
        .ok_or_else(|| conflict("runner does not hold the requested live lease"))?;
    if request.action != "release-if-drained" {
        let result = operate(&runner, &request.action, request.body).await?;
        return Ok((Some(lease), result));
    }
    // Keep the slot locked through stop, remote release and the final
    // page even if the API loses the response.
    let page = tokio::spawn(async move {
        let result = runner.release_if_drained().await;
        if result.is_ok() {
            slot.take();
        }
        result.map_err(|_| conflict("runner not drained or lease release failed"))
    })
    .await
    .map_err(internal)??;
    Ok((None, encode(page)?))
}

async fn operate(runner: &QueueRunner, action: &str, body: Value) -> ApiResult<Value> {
    match action {
        "page" => {
            let query: PageQuery = decode(body)?;
            encode(runner.page(query.finished.min(MAX_FINISHED)).await)
        }
        "entries" => {
            let request: EnqueueRequest = decode(body)?;
            if request.request.push.remote.as_deref() != Some("origin") {
                return Err(bad("managed queue requires a push to origin"));
            }
            encode(runner.enqueue(request.request).await.map_err(internal)?)
        }
        "act" => encode(runner.act(&decode(body)?).await.map_err(internal)?),
        "log" => {
            let chunk = runner
                .log(&decode(body)?)
                .await
                .map_err(internal)?
                .ok_or_else(|| (StatusCode::NOT_FOUND, "no such run log".into()))?;
            encode(chunk)
        }
        "drain" => {
            let request: DrainRequest = decode(body)?;
            let hold = Duration::from_secs(request.hold_secs.min(MAX_DRAIN_SECS));
            Ok(Value::Bool(runner.queue().drain_for(hold)))
        }
        _ => Err(bad("unknown managed action")),
    }
}
