//! One authenticated transfer per node. A single writer owns the private
//! staging directory across disconnects. Only flushed bytes are acknowledged;
//! probes and retries never renew either timer. A terminal receipt survives
//! loss of the final HTTP response, but no second checkout is allowed.
use super::{RouterState, State, StatusCode, StreamExt, GIT_TIMEOUT};
use aura_engine_cloud::{
    delta::{MAX_DELTA_BYTES, SEED_IDLE, SEED_LIMIT, SEED_PATH},
    workspace,
};
use axum::{
    body::Body,
    http::HeaderMap,
    response::{IntoResponse, Response},
};
use parking_lot::Mutex;
use std::{
    path::{Path, PathBuf},
    sync::Arc,
};
use tokio::{
    fs,
    io::AsyncWriteExt,
    sync::{mpsc, oneshot},
    time::{timeout_at, Instant},
};

pub(super) mod checkout;
mod transfer;

type Result<T> = std::result::Result<T, StatusCode>;

#[derive(PartialEq, Eq)]
struct Identity {
    commit: String,
    branch: String,
    size: u64,
    digest: Option<blake3::Hash>,
    grant: blake3::Hash,
}

fn field<'a>(headers: &'a HeaderMap, key: &str) -> Result<&'a str> {
    headers
        .get(key)
        .and_then(|v| v.to_str().ok())
        .ok_or(StatusCode::BAD_REQUEST)
}

impl Identity {
    fn parse(state: &RouterState, headers: &HeaderMap) -> Result<Self> {
        if !state.cloud.enabled() {
            return Err(StatusCode::NOT_FOUND);
        }
        state.cloud.authorize(headers, SEED_PATH)?;
        let commit = field(headers, "x-aura-commit")?;
        let branch = field(headers, "x-aura-branch")?;
        if !workspace::is_object_id(commit)
            || !branch.starts_with("aura/")
            || !workspace::is_branch_name(branch)
        {
            return Err(StatusCode::BAD_REQUEST);
        }
        // A pre-resume hub sends a single fixed-length request. Never accept
        // a partially specified resumable identity as a legacy request.
        let legacy = ["x-aura-size", "x-aura-digest", "x-aura-offset"]
            .iter()
            .all(|key| !headers.contains_key(*key));
        let size = field(
            headers,
            if legacy {
                "content-length"
            } else {
                "x-aura-size"
            },
        )?
        .parse()
        .map_err(|_| StatusCode::BAD_REQUEST)?;
        if size == 0 || size > MAX_DELTA_BYTES {
            return Err(StatusCode::PAYLOAD_TOO_LARGE);
        }
        let digest = if legacy {
            None
        } else {
            Some(
                blake3::Hash::from_hex(field(headers, "x-aura-digest")?)
                    .map_err(|_| StatusCode::BAD_REQUEST)?,
            )
        };
        Ok(Self {
            commit: commit.into(),
            branch: branch.into(),
            size,
            digest,
            grant: blake3::hash(field(headers, "authorization")?.as_bytes()),
        })
    }
}

#[derive(Default)]
pub(in crate::gateway) struct SeedSlot(Mutex<Option<Session>>);

struct Session {
    identity: Arc<Identity>,
    progress: Arc<Mutex<Progress>>,
    sender: mpsc::Sender<Attempt>,
}

#[derive(Default)]
struct Progress {
    offset: u64,
    result: Option<Result<()>>,
}

struct Attempt {
    offset: u64,
    body: Body,
    reply: oneshot::Sender<Result<()>>,
}

fn receipt(id: &Identity) -> Response {
    (
        StatusCode::NO_CONTENT,
        [
            ("x-aura-commit", id.commit.clone()),
            ("cache-control", "no-store".into()),
        ],
    )
        .into_response()
}

pub(in crate::gateway) async fn seed_status(
    State(state): State<RouterState>,
    headers: HeaderMap,
) -> Result<Response> {
    let id = Identity::parse(&state, &headers)?;
    if id.digest.is_none() {
        return Err(StatusCode::BAD_REQUEST);
    }
    let Some(offset) = confirmed_offset(&state.seed, &id)? else {
        start_setup(&state).await;
        return Ok(receipt(&id));
    };
    Ok((
        StatusCode::ACCEPTED,
        [
            ("x-aura-offset", offset.to_string()),
            ("cache-control", "no-store".into()),
        ],
    )
        .into_response())
}

/// How many bytes of `id`'s transfer the node has; `None` once it is
/// published.
fn confirmed_offset(seed: &SeedSlot, id: &Identity) -> Result<Option<u64>> {
    let slot = seed.0.lock();
    let Some(session) = slot.as_ref() else {
        return Ok(Some(0));
    };
    if *session.identity != *id {
        return Err(StatusCode::CONFLICT);
    }
    let progress = session.progress.lock();
    match progress.result {
        Some(result) => result.map(|()| None),
        None => Ok(Some(progress.offset)),
    }
}

/// Start the project's setup of the machine, which follows its seed
/// ([`super::setup`]): once, whichever answer confirms the seed first.
async fn start_setup(state: &RouterState) {
    if let Some(workspace) = state.cloud.workspace() {
        let data = state.config.data_dir.clone();
        state.setup.start(workspace.to_owned(), data).await;
    }
}

impl SeedSlot {
    fn submit(
        &self,
        cloud: Arc<crate::cloud_node::CloudNode>,
        id: Arc<Identity>,
        dir: PathBuf,
        attempt: Attempt,
    ) -> Result<()> {
        let mut slot = self.0.lock();
        if let Some(session) = slot.as_ref() {
            if *session.identity != *id || id.digest.is_none() {
                return Err(StatusCode::CONFLICT);
            }
            let progress = session.progress.lock();
            if let Some(result) = progress.result {
                // Publication may have raced a probe that still saw 202.
                // Acknowledge this identity without writing a second time.
                let _ = attempt.reply.send(result);
                return Ok(());
            }
            if progress.offset != attempt.offset {
                return Err(StatusCode::LOCKED);
            }
            return session
                .sender
                .try_send(attempt)
                .map_err(|_| StatusCode::LOCKED);
        }
        if attempt.offset != 0 {
            return Err(StatusCode::CONFLICT);
        }
        let (sender, receiver) = mpsc::channel(1);
        let progress = Arc::new(Mutex::new(Progress::default()));
        *slot = Some(Session {
            identity: id.clone(),
            progress: progress.clone(),
            sender,
        });
        tokio::spawn(transfer::run(
            cloud,
            id,
            dir,
            progress,
            attempt,
            receiver,
            Instant::now(),
        ));
        Ok(())
    }
}

pub(in crate::gateway) async fn workspace_seed_handler(
    State(state): State<RouterState>,
    headers: HeaderMap,
    body: Body,
) -> Result<Response> {
    let id = Arc::new(Identity::parse(&state, &headers)?);
    let dir = state.cloud.workspace().ok_or(StatusCode::CONFLICT)?;
    let offset = if id.digest.is_none() {
        0
    } else {
        field(&headers, "x-aura-offset")?
            .parse()
            .map_err(|_| StatusCode::BAD_REQUEST)?
    };
    let (reply, result) = oneshot::channel();
    state.seed.submit(
        state.cloud.clone(),
        id.clone(),
        dir.to_owned(),
        Attempt {
            offset,
            body,
            reply,
        },
    )?;
    result.await.map_err(|_| StatusCode::LOCKED)??;
    start_setup(&state).await;
    Ok(receipt(&id))
}
