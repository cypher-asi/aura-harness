//! Webhook ignitions: an HTTP listener on this computer only.
//!
//! `POST http://127.0.0.1:{port}/hooks/{hook_id}` with
//! `Authorization: Bearer {secret}` and a JSON body (or none) starts a run
//! of the workflow whose webhook ignition is `hook_id`, the body as its
//! ignition payload. Answers `202` with the run id.
//!
//! # Invariants
//!
//! * Bound to `127.0.0.1` only: nothing off this computer reaches it.
//! * Each hook has its own secret, shown once when made
//!   (`RotateWebhookSecret`); only a blake3 hash of it is stored. The
//!   presented secret is hashed and the hashes compared, so the compare
//!   leaks nothing about the secret.
//! * Bodies over [`MAX_BODY_BYTES`] are refused (413), and each hook takes
//!   at most [`MAX_PER_MINUTE`] calls a minute (429).
//! * Only an enabled workflow whose graph validates and whose ignition is
//!   still this hook runs (else 409); a run of it still going counts as
//!   busy (409). Each call is bounded by [`CALL_TIMEOUT`].
//! * Unknown hooks and bad secrets both answer 401, so a caller can't
//!   tell which hooks exist.

use super::{runs, summary, Session};
use aura_core_workflows::{Ignition, IgnitionFireKind, RunStatus};
use axum::extract::{DefaultBodyLimit, Path, State};
use axum::http::{HeaderMap, StatusCode};
use axum::routing::post;
use axum::{Json, Router};
use std::collections::{HashMap, VecDeque};
use std::sync::{Arc, Mutex, PoisonError};
use std::time::{Duration, Instant};
use tracing::{info, warn};

/// Ports tried in turn.
const PORTS: [u16; 5] = [19850, 19851, 19852, 19853, 19854];
/// Largest body a webhook takes.
pub(in crate::event_loop) const MAX_BODY_BYTES: usize = 64 * 1024;
/// Most calls a hook takes in a minute.
pub(in crate::event_loop) const MAX_PER_MINUTE: usize = 10;
/// Longest a call may take.
const CALL_TIMEOUT: Duration = Duration::from_secs(10);

/// What the routes share.
#[derive(Clone)]
struct Hooks {
    session: Session,
    calls: Arc<Mutex<HashMap<String, VecDeque<Instant>>>>,
}

/// Listen for webhooks, on the first free port of [`PORTS`]; the port is
/// noted for the URLs handed out.
pub(super) fn spawn(session: Session) {
    tokio::spawn(async move {
        for port in PORTS {
            let Ok(listener) = tokio::net::TcpListener::bind(("127.0.0.1", port)).await else {
                continue;
            };
            session.hub.workflows.live.set_hook_port(port);
            info!(port, "Workflow webhooks listening on 127.0.0.1");
            let app = router(session);
            if let Err(error) = axum::serve(listener, app).await {
                warn!(%error, "The workflow webhook listener stopped");
            }
            return;
        }
        warn!("No port free for workflow webhooks; webhook ignitions won't fire");
    });
}

fn router(session: Session) -> Router {
    let hooks = Hooks {
        session,
        calls: Arc::default(),
    };
    Router::new()
        .route("/hooks/{hook_id}", post(call))
        .layer(DefaultBodyLimit::max(MAX_BODY_BYTES))
        .with_state(hooks)
}

/// The URL of webhook `hook_id`, once the listener is up.
pub(super) fn url(session: &Session, hook_id: &str) -> Option<String> {
    let port = session.hub.workflows.live.hook_port()?;
    Some(format!("http://127.0.0.1:{port}/hooks/{hook_id}"))
}

/// A new secret: 64 hex digits from two random UUIDs.
pub(super) fn new_secret() -> String {
    format!(
        "{}{}",
        uuid::Uuid::new_v4().simple(),
        uuid::Uuid::new_v4().simple()
    )
}

/// The hash a secret is stored as.
pub(super) fn hash(secret: &str) -> String {
    blake3::hash(secret.as_bytes()).to_hex().to_string()
}

async fn call(
    State(hooks): State<Hooks>,
    Path(hook_id): Path<String>,
    headers: HeaderMap,
    body: axum::body::Bytes,
) -> (StatusCode, Json<serde_json::Value>) {
    let answer = tokio::time::timeout(CALL_TIMEOUT, answer(&hooks, &hook_id, &headers, &body));
    let (status, message) = match answer.await {
        Ok(Ok(run_id)) => {
            return (
                StatusCode::ACCEPTED,
                Json(serde_json::json!({ "run_id": run_id })),
            )
        }
        Ok(Err(refused)) => refused,
        Err(_) => (StatusCode::GATEWAY_TIMEOUT, "took too long".to_string()),
    };
    (status, Json(serde_json::json!({ "error": message })))
}

type Refused = (StatusCode, String);

/// Start the run `hook_id` asks for; its run id.
async fn answer(
    hooks: &Hooks,
    hook_id: &str,
    headers: &HeaderMap,
    body: &[u8],
) -> Result<String, Refused> {
    let unauthorized = || {
        (
            StatusCode::UNAUTHORIZED,
            "unknown hook or bad secret".to_string(),
        )
    };
    let secret = bearer(headers).ok_or_else(unauthorized)?;
    let session = &hooks.session;
    let hook = hook_id.to_string();
    let record = session
        .blocking(move |store| Ok(store.hook(&hook)?))
        .await
        .map_err(internal)?
        .ok_or_else(unauthorized)?;
    if hash(&secret) != record.secret_hash {
        return Err(unauthorized());
    }
    if !hooks.allow(hook_id) {
        return Err((
            StatusCode::TOO_MANY_REQUESTS,
            format!("at most {MAX_PER_MINUTE} calls a minute"),
        ));
    }
    let payload = payload(body)?;
    let workflow = runnable(session, &record.workflow_id, hook_id).await?;
    let run_id = runs::start(
        session,
        &session.hub,
        workflow,
        IgnitionFireKind::Webhook,
        payload,
    )
    .map_err(internal)?;
    Ok(run_id.to_string())
}

/// The workflow `id` when webhook `hook_id` may start it now.
async fn runnable(
    session: &Session,
    id: &aura_core_workflows::WorkflowId,
    hook_id: &str,
) -> Result<aura_core_workflows::Workflow, Refused> {
    let id = id.clone();
    let (workflow, last) = session
        .blocking(move |store| Ok((store.get(&id)?, store.runs(&id, None, 1)?)))
        .await
        .map_err(internal)?;
    let conflict = |why: &str| (StatusCode::CONFLICT, why.to_string());
    let workflow = workflow.ok_or_else(|| conflict("the workflow is gone"))?;
    let still_hooked = matches!(
        summary::ignition(&workflow),
        Some(Ignition::Webhook { hook_id: hooked }) if hooked == hook_id
    );
    if !workflow.enabled || !still_hooked || workflow.graph.validate().is_err() {
        return Err(conflict(
            "the workflow isn't enabled for this webhook, or can't run",
        ));
    }
    if last
        .first()
        .is_some_and(|run| run.status == RunStatus::Running)
    {
        return Err(conflict("a run of this workflow is still going"));
    }
    Ok(workflow)
}

impl Hooks {
    /// Whether `hook_id` may take another call this minute; counts it.
    fn allow(&self, hook_id: &str) -> bool {
        let mut calls = self.calls.lock().unwrap_or_else(PoisonError::into_inner);
        let times = calls.entry(hook_id.to_string()).or_default();
        let now = Instant::now();
        while times
            .front()
            .is_some_and(|t| now.duration_since(*t) >= Duration::from_secs(60))
        {
            times.pop_front();
        }
        if times.len() >= MAX_PER_MINUTE {
            return false;
        }
        times.push_back(now);
        true
    }
}

fn bearer(headers: &HeaderMap) -> Option<String> {
    let value = headers
        .get(axum::http::header::AUTHORIZATION)?
        .to_str()
        .ok()?;
    let secret = value.strip_prefix("Bearer ")?.trim();
    (!secret.is_empty()).then(|| secret.to_string())
}

/// The ignition payload of `body`: its JSON, or null when empty.
fn payload(body: &[u8]) -> Result<serde_json::Value, Refused> {
    if body.iter().all(u8::is_ascii_whitespace) {
        return Ok(serde_json::Value::Null);
    }
    serde_json::from_slice(body).map_err(|error| {
        (
            StatusCode::BAD_REQUEST,
            format!("the body isn't JSON: {error}"),
        )
    })
}

#[allow(clippy::needless_pass_by_value)] // `map_err` hands it over by value
fn internal(error: anyhow::Error) -> Refused {
    warn!(error = %format!("{error:#}"), "A workflow webhook call failed");
    (
        StatusCode::INTERNAL_SERVER_ERROR,
        "the call failed".to_string(),
    )
}

#[cfg(test)]
pub(super) fn test_router(session: Session) -> Router {
    router(session)
}
