//! A merge queue has a durable journal and exactly one landing lease.
//! Desktop transfers use the explicit managed handoff. A cloud hub only
//! follows an already running, verified incumbent and submits pushes.
//! Missing evidence or a failed poll never starts a VM or opens a gate.
//! See `docs/runner-handoff-hold.md` for the rollout boundary.

use crate::event_loop::subagents::AgentHub;
use aura_config::{QueueRunnerConfig, RunnerIdle};
use aura_engine_cloud::hub::CloudHub;
use aura_exec_merge_queue::forge::GhForge;
use aura_exec_merge_queue::lease::RemoteLease;
use aura_exec_merge_queue::runner::{LinkState, RunnerLink};
use aura_exec_merge_queue::{
    Enqueued, MergeQueue, MergeRequest, MergeStatus, Origin, QueueError, RepoPaths,
};
use std::path::PathBuf;
use std::sync::atomic::AtomicBool;
use std::sync::Arc;
use std::time::Duration;
use tokio::sync::{Notify, RwLock};
use tokio_util::sync::CancellationToken;
use tracing::warn;

mod follower;
mod host;
mod intent;
mod live;
mod local;
mod managed;
mod monitor;
mod preship;
mod progress;
pub(super) use progress::Progress;
mod provider;
pub(in crate::event_loop) use provider::retry_provider;
mod start;
mod status;
mod switch;

pub(super) use host::update_of;
pub(crate) use host::{rows, stop_all, stop_repo};
pub(crate) use preship::RunnerPreship;
pub(super) use switch::DRAIN;

/// How often the runner is polled while entries wait or run.
pub(super) const BUSY_POLL: Duration = Duration::from_secs(15);
/// Maximum delay between attempts to verify an unlinked incumbent.
const RETRY_AFTER: Duration = Duration::from_secs(2 * 60);
/// Finished entries each poll mirrors.
const POLL_PAGE: usize = 100;

/// The cloud connection shared by all queues.
static CLOUD: std::sync::Mutex<Option<Arc<CloudHub>>> = std::sync::Mutex::new(None);

/// Wake queues that opened before the cloud connection was ready.
pub(crate) fn attach_cloud(hub: &Arc<CloudHub>) {
    *lock(&CLOUD) = Some(Arc::clone(hub));
    provider::start(hub);
    for hook in host::live_hooks() {
        hook.wake.notify_one();
    }
}

/// The cloud hub, once the app made one.
pub(in crate::event_loop) fn cloud() -> Option<Arc<CloudHub>> {
    lock(&CLOUD).clone()
}

/// A hub in the cloud never has a local processor or desktop privileges.
#[derive(Clone, Copy, PartialEq, Eq)]
enum PlacementMode {
    Local,
    Cloud,
    Follower,
}

impl From<bool> for PlacementMode {
    fn from(cloud: bool) -> Self {
        if cloud {
            Self::Cloud
        } else {
            Self::Local
        }
    }
}

/// One repo's runner, from the hub.
pub(super) struct RunnerHook {
    /// Its repo's key, its common dir, which its programmed instance has
    key: String,
    config: QueueRunnerConfig,
    follower: bool,
    queue_dir: PathBuf,
    lease: Arc<RemoteLease>,
    gate: Arc<AtomicBool>,
    link: RwLock<Option<Arc<RunnerLink>>>,
    wake: Notify,
    operation: tokio::sync::Mutex<()>,
    stop_generation: std::sync::atomic::AtomicU64,
    submissions: RwLock<()>,
    placement: std::sync::Mutex<Option<switch::Placement>>,
    /// A single handoff, either awaiting Git or connecting to the new owner.
    transferring: std::sync::Mutex<Option<managed::Transfer>>,
    /// Cancelled while the user chose local; replaced by an explicit
    /// request for cloud, which `resume` then wakes the poll for.
    local: std::sync::Mutex<CancellationToken>,
    resume: Notify,
    /// What its HOST row shows, and the QUEUE tab says of it
    status: std::sync::Mutex<status::Shown>,
    /// What the QUEUE tab says of it changed
    changed: Notify,
    /// Starts the hub's processor the first time merges land here
    processor: local::LocalProcessor,
}

/// What the poll needs from the service.
pub(super) struct PollJob {
    pub(super) agents: Arc<AgentHub>,
    pub(super) queue: MergeQueue,
    /// The repo's target, as it is when the runner starts
    pub(super) target: Arc<aura_exec_merge_queue::TargetFollower>,
    pub(super) top: PathBuf,
    pub(super) quit: CancellationToken,
}

impl RunnerHook {
    /// One fenced hook for both placements. Resolve the saved choice once,
    /// before consulting any legacy cloud credentials.
    pub(super) async fn from_env(
        repo: &RepoPaths,
        forge: Arc<GhForge>,
        cloud_hub: bool,
    ) -> Arc<Self> {
        let mut config = QueueRunnerConfig::from_env().unwrap_or_else(|error| {
            warn!(%error, "Bad cloud runner settings, using safe placement defaults");
            QueueRunnerConfig {
                enabled: false,
                ..QueueRunnerConfig::default()
            }
        });
        let placement =
            switch::initial_placement(repo, cloud_hub, config.enabled, boxd_key_set).await;
        // Placement governs startup, not authorization for a later explicit switch.
        config.enabled = true;
        let hook = Arc::new(Self::new(config, repo, Some(forge), placement));
        host::register(&hook);
        hook
    }

    fn new(
        config: QueueRunnerConfig,
        repo: &RepoPaths,
        forge: Option<Arc<GhForge>>,
        placement: PlacementMode,
    ) -> Self {
        let start_cloud = placement != PlacementMode::Local;
        let local = CancellationToken::new();
        let gate = Arc::new(AtomicBool::new(!start_cloud));
        let mut shown = status::Shown::new(repo_name(repo));
        if !start_cloud {
            local.cancel();
            shown.stopped();
        }
        let lease = follower::lease(repo, forge, placement).with_takeover_gate(Arc::clone(&gate));
        Self {
            key: host::repo_key(repo),
            follower: placement == PlacementMode::Follower,
            queue_dir: repo.queue_dir(),
            config,
            lease: Arc::new(lease),
            gate,
            link: RwLock::new(None),
            wake: Notify::new(),
            placement: Default::default(),
            transferring: Default::default(),
            operation: Default::default(),
            stop_generation: Default::default(),
            submissions: Default::default(),
            local: std::sync::Mutex::new(local),
            resume: Notify::new(),
            status: std::sync::Mutex::new(shown),
            changed: Notify::new(),
            processor: local::LocalProcessor::default(),
        }
    }

    /// The current local choice: cancelled while merges land here by request.
    fn local_token(&self) -> CancellationToken {
        lock(&self.local).clone()
    }

    /// The lease the hub's integrator lands with.
    pub(super) fn lease(&self) -> Arc<RemoteLease> {
        Arc::clone(&self.lease)
    }

    /// What the QUEUE tab says of the runner: where merges land, or why
    /// they wait.
    pub(super) fn line(&self) -> String {
        lock(&self.placement)
            .as_ref()
            .map_or_else(|| lock(&self.status).line(), switch::Placement::line)
    }

    /// When a poll last reached the runner, Unix seconds.
    pub(super) fn heard_at(&self) -> Option<i64> {
        lock(&self.status).heard_at()
    }

    /// Whether the runner is there to start runs ([`super::stall`]).
    pub(super) fn liveness(&self) -> super::stall::RunnerLiveness {
        lock(&self.status).liveness()
    }

    /// Wait until what the QUEUE tab or MEMBERS says of the runner
    /// changed.
    pub(super) async fn changed(&self) {
        self.changed.notified().await;
    }

    /// Change what the runner's HOST row shows; the QUEUE tab and its
    /// member row follow when what they say changed.
    fn show(&self, change: impl FnOnce(&mut status::Shown)) {
        let changed = {
            let mut shown = lock(&self.status);
            let before = (shown.line(), shown.says());
            change(&mut shown);
            (shown.line(), shown.says()) != before
        };
        if changed {
            self.changed.notify_one();
        }
    }

    /// Queue `request`: through the runner when it is up, else in the
    /// hub's queue alone, which the runner is sent once it is up (or the
    /// hub lands, once the runner is stopped).
    pub(super) async fn forward(
        &self,
        queue: &MergeQueue,
        request: MergeRequest,
    ) -> Result<Enqueued, QueueError> {
        let _admitted = self.submissions.read().await;
        let slot = self.link.read().await;
        let link = slot.as_ref();
        let enqueued = match link {
            Some(link) => link.forward(request).await,
            None => queue.enqueue(request).await,
        };
        self.wake.notify_one();
        enqueued
    }

    /// A change by hand: through the runner when it is up (the hub's
    /// queue too, so the tab shows it), else in the hub's queue. While no
    /// runner is linked (asleep, recycled, not started yet) and the hub
    /// doesn't hold the lease, a change to an entry is kept there to send
    /// the runner once linked: it may wake with the entry still waiting
    /// ([`MergeQueue::act_unsent`]).
    pub(super) async fn act(
        &self,
        queue: &MergeQueue,
        action: aura_exec_merge_queue::QueueAction,
        by: &str,
    ) -> Result<aura_exec_merge_queue::runner::ActAnswer, QueueError> {
        let _admitted = self.submissions.read().await;
        let slot = self.link.read().await;
        let link = slot.as_ref();
        if self.follower {
            return Ok(Err(aura_exec_merge_queue::Refused(
                "Cloud hubs can submit pushes and observe the queue. Change it from the controlling desktop.".into(),
            )));
        }
        let done = match link {
            Some(link) => link.act(action, by).await,
            None if self.lease.holds().await => queue.act(action, by).await,
            None => queue.act_unsent(action, by).await,
        };
        self.wake.notify_one();
        done
    }

    /// Whether the hub's scan of GitHub's open PRs may run: only while
    /// the hub holds the landing lease (the runner scans otherwise).
    pub(super) async fn scan_guard(&self) -> Option<tokio::sync::RwLockReadGuard<'_, ()>> {
        let guard = self.submissions.read().await;
        self.lease.holds().await.then_some(guard)
    }

    /// One poll of `link`; who lands now.
    async fn poll(&self, link: &RunnerLink, job: &PollJob) -> LinkState {
        let poll = if self.follower {
            link.poll_follower(POLL_PAGE).await
        } else {
            link.poll(POLL_PAGE).await
        };
        self.show(|shown| shown.heard(link.last_error()));
        // Only the desktop may fetch branches for speculative scans.
        if !self.follower {
            scan_added(&poll.added, job).await;
        }
        poll.state
    }

    /// Update the HOST row after a poll found `state` (`None`: no runner
    /// yet), reading the machine's state when the runner answered idle.
    async fn note(&self, state: Option<LinkState>, busy: bool) {
        let machine = lock(&self.status).machine();
        let asleep = match (state, machine, cloud()) {
            (Some(LinkState::Runner), Some(machine), Some(cloud)) if !busy && !self.follower => {
                status::is_asleep(cloud.fleet().provider().as_ref(), &machine).await
            }
            _ => false,
        };
        self.show(|shown| shown.observe(status::state_of(state, busy, asleep)));
    }
}

/// Tell the agents whose work overlaps an entry the runner had that the
/// hub's queue lacked, `added` to it.
async fn scan_added(added: &[aura_exec_merge_queue::EntryId], job: &PollJob) {
    for id in added {
        super::overlap::scan(&job.agents, &job.queue, &job.target.target(), id).await;
    }
}

/// Legacy desktop default for queues with no saved placement.
async fn boxd_key_set() -> bool {
    tokio::task::spawn_blocking(crate::integrations::cloud::cloud_configured_now)
        .await
        .unwrap_or(false)
}

/// Whether `queue` has entries waiting or running.
async fn queue_busy(queue: &MergeQueue) -> bool {
    queue
        .entries()
        .await
        .iter()
        .any(|entry| matches!(entry.status, MergeStatus::Queued | MergeStatus::Running))
}

fn lock<T>(mutex: &std::sync::Mutex<T>) -> std::sync::MutexGuard<'_, T> {
    mutex
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner)
}

/// Poll linked runners less often when the queue is idle.
fn idle_pause(busy: bool, config: &QueueRunnerConfig) -> Duration {
    if busy {
        return BUSY_POLL;
    }
    match config.idle {
        RunnerIdle::Awake => Duration::from_secs(60),
        RunnerIdle::Hibernate | RunnerIdle::Suspend => {
            Duration::from_secs(config.idle_secs.saturating_add(10 * 60))
        }
    }
}

/// The origin the hub's registry has for the agent code `origin` names:
/// an entry the runner's PR scan queued knows only the code.
fn fill_origin(agents: &AgentHub, origin: &Origin) -> Option<Origin> {
    let code = origin.agent_name.as_deref()?;
    let found = super::scan::owner_of(agents, code)?;
    Some(Origin {
        found_on_github: origin.found_on_github,
        ..found
    })
}

/// The repo's name as its row shows it: its folder's name.
pub(super) fn repo_name(repo: &RepoPaths) -> String {
    repo.top.file_name().map_or_else(
        || repo.top.display().to_string(),
        |name| name.to_string_lossy().into_owned(),
    )
}

/// A distinct owner even if two hubs use the same absolute checkout path.
/// A restarted hub waits for an unclean predecessor's lease to expire.
fn hub_owner(repo: &RepoPaths) -> String {
    use std::hash::{Hash, Hasher};
    static SESSION: std::sync::OnceLock<uuid::Uuid> = std::sync::OnceLock::new();
    let mut hasher = std::collections::hash_map::DefaultHasher::new();
    repo.common.hash(&mut hasher);
    let session = SESSION.get_or_init(uuid::Uuid::new_v4);
    format!("hub:{session}:{:016x}", hasher.finish())
}

#[cfg(test)]
mod tests;
