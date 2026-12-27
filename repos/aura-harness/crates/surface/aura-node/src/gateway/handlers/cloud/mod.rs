//! Routes a cloud node serves for its hub and its peers.
//!
//! | Route | Caller | Purpose |
//! |---|---|---|
//! | `GET /v1/host` | hub | this machine's [`HostStats`] |
//! | `GET /v1/cloud/processes` | hub | what the hosted agents have under way, asked before a restart |
//! | `POST /v1/sync/import` | hub | seed an agent's record before it runs here |
//! | `POST /v1/sync/seal/:agent_id` | hub | stop writing for an agent, report its final head |
//! | `PUT /v1/sync/session/:agent_id` | hub | the conversation the agent's first run here continues |
//! | `GET /v1/sync/session/:agent_id` | hub | the agent's current session checkpoint, to keep a copy |
//! | `POST /v1/sync/session/:agent_id/new` | hub | start a new session (`/new`) |
//! | `GET /v1/sync/traces?agent=` | hub | the agent's newest trace runs, whole |
//! | `POST /v1/workspace/work` | hub | inspect, checkpoint or restore the assigned member's checkout |
//! | `GET /v1/workspace/patch` | hub | the agent's work as a patch |
//! | `GET /v1/workspace/branch-bundle?branch=` | hub | one of the agent's branches as a git bundle, to publish |
//! | `GET, POST /v1/workspace/seed` | hub | initialize an empty managed workspace once |
//! | `GET /v1/workspace/setup` | hub | how the project's setup script, run once after the seed, went ([`setup`]) |
//! | `PUT /v1/cloud/skills/:agent_id` | hub | the agent's skill folders, for `load_skill` |
//! | `POST /v1/mesh/mail` | hub, peers | one message for an agent here |
//! | `WS /v1/mesh` | hub | mail both ways, directory, host stats, keep-alive |
//! | `POST /v1/queue/managed` | API over loopback | the only queue route on a managed runner |
//! | `POST /v1/queue/start` | hub | host the repo's merge queue runner, its spec kept for the node's next start |
//! | `POST /v1/queue/entries` | hub | queue a push in it |
//! | `POST /v1/queue/files` | hub | an entry's changed files |
//! | `GET /v1/queue/page?finished=` | hub | the queue, for the Queue tab and notices |
//! | `POST /v1/queue/handoff` | hub | take in the entries the hub ran |
//! | `POST /v1/queue/act` | hub | a change by hand: requeue, cancel, prioritize, unpark, hold, resume |
//! | `WS /v1/queue/live` | hub | the runner's live feed: each run's steps and check output as they happen |
//! | `POST /v1/queue/log` | hub | part of a run's whole log, from a byte on |
//! | `POST /v1/queue/release` | hub | stop landing, give the lease up and drop the kept spec |
//! | `POST /v1/queue/restart` | hub | replace a stuck runner with a fresh one, keeping its lease |
//! | `GET /v1/builds/:build/packed` | hub, a machine with the build's capability | a cached cloud build, gzipped ([`builds`]) |
//!
//! Except for managed runners (which also support local node auth),
//! every route sits behind the cloud-node token check
//! ([`crate::cloud_node::CloudNode::authorize`]) and answers `404` on a
//! node that is not a cloud node. A packed build also opens with its own
//! capability ([`builds::opens_build`]).

use std::collections::{BTreeMap, HashMap};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, PoisonError, RwLock};
use std::time::{Duration, Instant};

use aura_agent::checkpoint::{SessionCheckpoint, CHECKPOINT_VERSION};
use aura_agent_kernel::{ExecutorRouter, Kernel, KernelConfig};
use aura_core_protocol::cloud::{
    MeshFrame, MeshMail, MeshMailKind, MeshPeer, MeshProcess, MeshSpawnDone, SealResponse,
    SessionSaved, SessionStarted, SyncImport, SyncImported, TracePage, WorkspacePatch,
    MESH_PROCESS_AGENT, MESH_PROTOCOL,
};
use aura_core_types::{AgentId, Transaction};
use aura_engine::agents::{AgentInfo, AgentState, MessageKind, RemoteMail, RemoteRouter, ThreadId};
use aura_engine_cloud::mesh::{global_thread, MailBook};
use aura_engine_cloud::replica::verify_page;
use axum::extract::ws::{Message as WsMessage, WebSocket, WebSocketUpgrade};
use axum::extract::{Path as AxumPath, Query, State};
use axum::http::StatusCode;
use axum::response::{IntoResponse, Response};
use axum::Json;
use futures_util::{SinkExt, StreamExt};
use parking_lot::Mutex;
use serde::Deserialize;
use tokio::sync::mpsc;

use crate::cloud_node::CloudNode;
use crate::gateway::RouterState;

mod branch_bundle;
mod builds;
mod file_lock;
mod keepalive;
mod mesh;
mod patch;
mod queue;
mod queue_boot;
mod queue_live;
mod queue_managed;
mod queue_watchdog;
mod seed;
mod setup;
mod skills;
mod sync;
#[cfg(test)]
mod tests;
mod uploads;
mod watch;
mod work_recovery;

pub(in crate::gateway) use work_recovery::work_handler;

pub(in crate::gateway) use branch_bundle::{branch_bundle_handler, recall_branches_handler};

pub(in crate::gateway) use builds::{
    builds_packed_handler, opens_build, publish_builds, BuildCacheSlot,
};
pub(in crate::gateway) use keepalive::keep_awake;
pub(in crate::gateway) use mesh::{mesh_mail_handler, mesh_ws_handler};
pub(in crate::gateway) use patch::workspace_patch_handler;
pub(in crate::gateway) use queue::{
    queue_act_handler, queue_drain_handler, queue_enqueue_handler, queue_files_handler,
    queue_handoff_handler, queue_log_handler, queue_page_handler, queue_preship_handler,
    queue_preship_job_handler, queue_release_handler, queue_release_if_drained_handler,
    queue_restart_handler, queue_start_handler,
};
pub(in crate::gateway) use queue_boot::resume_saved_runner;
pub(in crate::gateway) use queue_live::queue_live_handler;
pub(in crate::gateway) use queue_managed::{queue_managed_handler, ManagedMode};
pub(in crate::gateway) use queue_watchdog::watch_queue;
pub(in crate::gateway) use seed::{seed_status, workspace_seed_handler, SeedSlot};
pub(in crate::gateway) use setup::{workspace_setup_handler, SetupSlot};
pub(in crate::gateway) use skills::skills_put_handler;
pub use skills::HUB_SKILLS_DIR;
pub(in crate::gateway) use sync::{
    host_handler, recall_release_handler, recall_seal_handler, sync_import_handler,
    sync_seal_handler, sync_session_get_handler, sync_session_new_handler,
    sync_session_put_handler, sync_traces_handler,
};
pub(in crate::gateway) use uploads::{upload_part_handler, PART_BODY_LIMIT};
pub(in crate::gateway) use watch::processes_handler;

/// Largest patch served.
const MAX_PATCH_BYTES: usize = 64 * 1024 * 1024;
/// Limit on the git commands behind the patch.
const GIT_TIMEOUT: Duration = Duration::from_secs(60);
/// Longest a seal waits for the agent's writes in flight to end.
const SEAL_DRAIN: std::time::Duration = std::time::Duration::from_secs(30);

/// How often host stats go up the hub socket.
const HOST_STATS_EVERY: Duration = Duration::from_secs(5);
/// How often the hosted agents' heads are compared with what the hub
/// was last told.
const HEAD_WATCH_EVERY: Duration = Duration::from_secs(1);
/// How often the hosted agents' turns and spawned agents are compared
/// with what the hub was last told.
const PROCESS_WATCH_EVERY: Duration = Duration::from_secs(1);
/// Limit on a direct send to a peer node.
const PEER_TIMEOUT: Duration = Duration::from_secs(15);
/// Runs of an agent served per traces call: its open run and the ones
/// before it, which may have changed since the hub's last copy.
const TRACE_RUNS_SERVED: usize = 3;
/// Most frames kept for the hub while its socket is down.
const MAX_PENDING: usize = 1024;

type ApiResult<T> = Result<T, (StatusCode, String)>;

fn not_cloud() -> (StatusCode, String) {
    (StatusCode::NOT_FOUND, "not a cloud node".to_string())
}

// Managed images expose one fixed root-owned alias for atomic publication.
// Never follow arbitrary links: private assets require a symlink-free root.
async fn managed_root(root: std::path::PathBuf) -> std::path::PathBuf {
    if root == std::path::Path::new("/workspace") {
        return image_workspace(std::path::Path::new("/")).await;
    }
    root
}

// The published image and the original directory layout are both supported.
// Resolve just the image's fixed alias. Keep all other links visible to the
// caller's own path checks.
async fn image_workspace(image: &std::path::Path) -> std::path::PathBuf {
    let root = image.join("workspace");
    let target = image.join("var/lib/aura-workspaces/current");
    if tokio::fs::read_link(&root)
        .await
        .is_ok_and(|link| link == target)
    {
        return target;
    }
    root
}

/// One private asset operation. Never echo paths, data or decoder errors.
pub(in crate::gateway) async fn asset_handler(
    State(state): State<RouterState>,
    body: axum::body::Bytes,
) -> ApiResult<impl IntoResponse> {
    if !state.cloud.enabled() {
        return Err(not_cloud());
    }
    let root = state
        .cloud
        .workspace()
        .ok_or_else(|| {
            (
                StatusCode::CONFLICT,
                "AURA_WORKSPACE is not set".to_string(),
            )
        })?
        .to_path_buf();
    let root = managed_root(root).await;
    let request = serde_json::from_slice(&body).map_err(|_| bad("invalid asset request"))?;
    let reply =
        tokio::task::spawn_blocking(move || aura_exec_tools::assets::execute(&root, request))
            .await
            .map_err(|_| {
                (
                    StatusCode::INTERNAL_SERVER_ERROR,
                    "asset worker failed".into(),
                )
            })?
            .map_err(|_| bad("asset operation refused"))?;
    let bytes = serde_json::to_vec(&reply).map_err(|_| {
        (
            StatusCode::INTERNAL_SERVER_ERROR,
            "invalid asset reply".into(),
        )
    })?;
    if bytes.len() > aura_engine_cloud::hub::node_client::ASSET_JSON_LIMIT {
        return Err((
            StatusCode::PAYLOAD_TOO_LARGE,
            "asset reply too large".into(),
        ));
    }
    Ok((
        [(axum::http::header::CONTENT_TYPE, "application/json")],
        bytes,
    ))
}

fn bad(message: impl Into<String>) -> (StatusCode, String) {
    (StatusCode::BAD_REQUEST, message.into())
}

fn parse_agent(hex: &str) -> ApiResult<AgentId> {
    AgentId::from_hex(hex.trim()).map_err(|err| bad(format!("invalid agent id: {err}")))
}

fn sealed(agent: AgentId) -> (StatusCode, String) {
    (
        StatusCode::CONFLICT,
        format!("agent {agent} is sealed on this node"),
    )
}

fn storage(e: &aura_store_db::StoreError) -> (StatusCode, String) {
    (
        StatusCode::INTERNAL_SERVER_ERROR,
        format!("storage error: {e}"),
    )
}

/// Stop every chat run and wait (up to [`SEAL_DRAIN`]) for them to end. A
/// cloud node only runs its hub's agent.
async fn end_chat_runs(state: &RouterState) {
    for run in state.chat_runs.iter() {
        run.shutdown.cancel();
    }
    let deadline = tokio::time::Instant::now() + SEAL_DRAIN;
    while !state.chat_runs.is_empty() && tokio::time::Instant::now() < deadline {
        tokio::time::sleep(std::time::Duration::from_millis(50)).await;
    }
}

/// Wait (up to [`SEAL_DRAIN`]) for a turn the scheduler runs for `agent`
/// (mail) to end, and hold its claim so none starts.
async fn hold_claim(
    state: &RouterState,
    agent: AgentId,
) -> ApiResult<aura_engine::scheduler::ProcessingClaim> {
    tokio::time::timeout(SEAL_DRAIN, state.scheduler.processing_claim(agent))
        .await
        .map_err(|_| {
            (
                StatusCode::CONFLICT,
                format!("agent {agent} is still writing; try again"),
            )
        })?
        .map_err(|e| (StatusCode::INTERNAL_SERVER_ERROR, format!("claim: {e}")))
}

/// The node's half of the mesh: the hub socket, the peer directory and
/// mail ids. Also this node's [`RemoteRouter`].
pub struct MeshNode {
    node: Arc<CloudNode>,
    directory: RwLock<HashMap<AgentId, MeshPeer>>,
    uplink: Mutex<Option<mpsc::UnboundedSender<MeshFrame>>>,
    pending: Mutex<Vec<MeshFrame>>,
    /// Mail for the hub, by id, until the hub acks it: a socket can close
    /// with mail on its way (its hub quit or crashed), so each hub socket
    /// is sent all of it, and the hub drops a copy it took already.
    unacked: Mutex<BTreeMap<u64, MeshMail>>,
    /// When a hub socket opened or closed last, or the node started.
    hub_seen: Mutex<Instant>,
    next_id: AtomicU64,
    seen: MailBook,
    http: reqwest::Client,
    /// The preview links of the agents here ([`crate::preview`]).
    pub(crate) previews: Arc<crate::preview::NodePreviews>,
    /// Integration calls sent up the hub socket ([`crate::hub_tools`]).
    pub(crate) calls: Arc<crate::hub_tools::HubCalls>,
}

impl std::fmt::Debug for MeshNode {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("MeshNode").finish_non_exhaustive()
    }
}

impl MeshNode {
    /// The mesh state of `node`.
    #[must_use]
    pub fn new(node: Arc<CloudNode>) -> Arc<Self> {
        Arc::new(Self {
            node,
            directory: RwLock::new(HashMap::new()),
            uplink: Mutex::new(None),
            pending: Mutex::new(Vec::new()),
            unacked: Mutex::new(BTreeMap::new()),
            hub_seen: Mutex::new(Instant::now()),
            next_id: AtomicU64::new(aura_engine_cloud::mesh::first_mail_id()),
            seen: MailBook::new(),
            http: reqwest::Client::builder()
                .timeout(PEER_TIMEOUT)
                .build()
                .unwrap_or_default(),
            previews: crate::preview::NodePreviews::new(),
            calls: Arc::new(crate::hub_tools::HubCalls::new()),
        })
    }

    fn node_id(&self) -> String {
        self.node
            .node_id()
            .unwrap_or_else(|| "unclaimed".to_string())
    }

    /// What the hub's directory says of `agent`, if it lists it.
    fn peer(&self, agent: AgentId) -> Option<MeshPeer> {
        self.directory
            .read()
            .unwrap_or_else(PoisonError::into_inner)
            .get(&agent)
            .cloned()
    }

    /// Send `frame` to the hub, or keep it until the hub reconnects. Mail
    /// is kept until the hub acks it ([`Self::unacked_mail`]).
    pub fn to_hub(&self, frame: MeshFrame) {
        if let MeshFrame::Mail(mail) = &frame {
            let mut unacked = self.unacked.lock();
            unacked.insert(mail.id, mail.clone());
            while unacked.len() > MAX_PENDING {
                unacked.pop_first();
            }
        }
        let sender = self.uplink.lock().clone();
        if let Some(sender) = sender {
            if sender.send(frame.clone()).is_ok() {
                return;
            }
        }
        if matches!(frame, MeshFrame::Mail(_)) {
            return;
        }
        let mut pending = self.pending.lock();
        if pending.len() >= MAX_PENDING {
            pending.remove(0);
        }
        pending.push(frame);
    }

    /// How long no hub socket has been open: zero while one is.
    pub(super) fn hub_away(&self) -> Duration {
        if self.uplink.lock().is_some() {
            return Duration::ZERO;
        }
        self.hub_seen.lock().elapsed()
    }

    /// Note a hub socket opening or closing.
    fn saw_hub(&self) {
        *self.hub_seen.lock() = Instant::now();
    }

    /// The mail the hub has not acked, oldest first.
    pub(super) fn unacked_mail(&self) -> Vec<MeshMail> {
        self.unacked.lock().values().cloned().collect()
    }

    /// The hub took mail `id` that `from_node` sent, delivered or not.
    pub(super) fn acked(&self, from_node: &str, id: u64, error: Option<&str>) {
        if from_node != self.node_id() || self.unacked.lock().remove(&id).is_none() {
            return;
        }
        if let Some(error) = error {
            tracing::info!(
                mail = id,
                error,
                "the hub could not deliver mail from this node"
            );
        }
    }

    fn mail_frame(&self, mail: &RemoteMail) -> MeshMail {
        let node = self.node_id();
        MeshMail {
            id: self.next_id.fetch_add(1, Ordering::Relaxed),
            from_node: node.clone(),
            thread: global_thread(&node, &mail.thread.0),
            subject: mail.subject.clone(),
            from: mail.from.to_hex(),
            from_name: mail.from_name.clone(),
            to: mail.to.to_hex(),
            kind: match mail.kind {
                MessageKind::Request => MeshMailKind::Request,
                MessageKind::Reply => MeshMailKind::Reply,
            },
            attachments: mail.attachments.clone(),
            text: mail.text.clone(),
            sent_ms: u64::try_from(chrono::Utc::now().timestamp_millis()).unwrap_or(0),
        }
    }
}

/// Turn a mesh message into mail for this node's host.
fn remote_mail(mail: &MeshMail) -> Result<RemoteMail, String> {
    Ok(RemoteMail {
        from: AgentId::from_hex(&mail.from).map_err(|e| format!("bad sender: {e}"))?,
        // On one line: it is shown in the prompt the recipient gets.
        from_name: mail
            .from_name
            .split_whitespace()
            .collect::<Vec<_>>()
            .join(" "),
        to: AgentId::from_hex(&mail.to).map_err(|e| format!("bad recipient: {e}"))?,
        kind: match mail.kind {
            MeshMailKind::Request => MessageKind::Request,
            MeshMailKind::Reply => MessageKind::Reply,
        },
        thread: ThreadId(mail.thread.clone()),
        subject: mail.subject.clone(),
        attachments: mail.attachments.clone(),
        text: mail.text.clone(),
    })
}

/// [`RemoteRouter`] for a cloud node: every message goes to the hub,
/// which checks its sender and passes it on (`docs/cloud-isolation.md`
/// I5). A node never sends to another node.
pub struct MeshRouter(pub Arc<MeshNode>);

impl RemoteRouter for MeshRouter {
    fn name_of(&self, agent: AgentId) -> Option<String> {
        self.0
            .directory
            .read()
            .unwrap_or_else(PoisonError::into_inner)
            .get(&agent)
            .map(|peer| peer.name.clone())
    }

    fn route(&self, mail: RemoteMail) -> Result<(), String> {
        if !self
            .0
            .directory
            .read()
            .unwrap_or_else(PoisonError::into_inner)
            .contains_key(&mail.to)
        {
            return Err(format!("unknown agent {}", mail.to));
        }
        let frame = self.0.mail_frame(&mail);
        self.0.to_hub(MeshFrame::Mail(frame));
        Ok(())
    }

    fn peers(&self, _root: AgentId) -> Vec<serde_json::Value> {
        self.0
            .directory
            .read()
            .unwrap_or_else(PoisonError::into_inner)
            .values()
            .map(|peer| {
                // The code agents address each other by, as the hub's
                // own `list_agents` shows it.
                serde_json::json!({
                    "agent_id": peer.agent_id,
                    "code": aura_engine::code_in_name(&peer.name),
                    "name": peer.name,
                    "node": peer.node_id,
                    "remote": true,
                })
            })
            .collect()
    }
}
