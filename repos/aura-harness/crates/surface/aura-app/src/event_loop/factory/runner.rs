//! The merge queue's cloud runner, from the hub's side
//! (`docs/merge-queue-runner.md` §4, §6): on unless `AURA_QUEUE_RUNNER`
//! is off, for every repo on GitHub, once a boxd key is set.
//!
//! - Merges wait for the runner from the start: the hub's lease's
//!   takeover gate starts shut, so while the runner is on this computer
//!   builds, tests and lands nothing.
//! - Once the cloud hub is there, the runner is started on its machine
//!   ([`CloudHub::start_queue_runner`]); from then on every push goes to
//!   the hub's queue first, as its journal, and on to the runner
//!   ([`RunnerLink::forward`]), and a poll mirrors the runner's queue into
//!   the hub's, so the Queue tab, the agents' notices and the
//!   broken-target reports read the hub's queue as always.
//! - A runner that can't be reached or can't start keeps merges waiting,
//!   as its HOST row and the QUEUE tab say, and is started again every
//!   [`RESTART_AFTER`]. A stop opens the gate: the hub then lands once
//!   the runner's lease is gone. One landing owner at a time, always.
//! - The user stops a runner for good (the HOST tab's Stop,
//!   `/cloud stop-runner`). The app's [`supervisor`] keeps the queue
//!   landing without the user: a runner in trouble (its lease ran out,
//!   its node is silent, it starts nothing) has its machine recycled,
//!   twice, and then the queue is handed back to this computer and the
//!   runner tried again an hour later. Its ladder is saved with the
//!   queue ([`ladder`]), so a restart of the app goes on up it. A busy
//!   runner on an older build is drained and upgraded between entries
//!   ([`update`]), and a new build is on probation until it lands
//!   ([`probation`]); one that fails it is reported and rolled back
//!   ([`rollback`]).
//!
//! The poll runs every [`BUSY_POLL`] while entries wait or run, and
//! rarely when none does, so an idle runner can hibernate.
//!
//! [`CloudHub::start_queue_runner`]: aura_engine_cloud::hub::CloudHub::start_queue_runner

use crate::event_loop::subagents::AgentHub;
use aura_config::{QueueRunnerConfig, RunnerIdle};
use aura_engine_cloud::hub::CloudHub;
use aura_exec_merge_queue::credentials::GitCredentials;
use aura_exec_merge_queue::lease::{LeaseTimes, RemoteLease};
use aura_exec_merge_queue::runner::{LinkState, RunnerLink};
use aura_exec_merge_queue::{
    Enqueued, MergeQueue, MergeRequest, MergeStatus, Origin, QueueError, RepoPaths,
};
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::time::{Duration, Instant};
use supervisor::{Action, Ladder};
use tokio::sync::{Notify, RwLock};
use tokio_util::sync::CancellationToken;
use tracing::{info, warn};

mod facts;
mod host;
mod ladder;
mod live;
mod local;
mod monitor;
mod preship;
mod probation;
mod provider;
mod rollback;
mod start;
mod status;
mod supervisor;
mod switch;
mod update;

pub(super) use host::update_of;
pub(crate) use host::{rows, stop_all, stop_repo};
pub(crate) use preship::RunnerPreship;

/// How often the runner is polled while entries wait or run.
pub(super) const BUSY_POLL: Duration = Duration::from_secs(15);
/// How long a failed start waits before it is tried again.
const RESTART_AFTER: Duration = Duration::from_secs(2 * 60);
/// Why the app stopped a runner, when the ladder doesn't say.
const HANDED_BACK: &str = "it landed nothing while merges waited";
/// Finished entries each poll mirrors.
const POLL_PAGE: usize = 100;

/// The cloud hub, once the app made one: the runner starts on it.
static CLOUD: std::sync::Mutex<Option<Arc<CloudHub>>> = std::sync::Mutex::new(None);

/// The app made its cloud hub: queues with the runner on start theirs,
/// those opened before it at once.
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

/// One repo's runner, from the hub.
pub(super) struct RunnerHook {
    /// Its repo's key, its common dir, which its programmed instance has
    key: String,
    config: QueueRunnerConfig,
    lease: Arc<RemoteLease>,
    gate: Arc<AtomicBool>,
    link: RwLock<Option<Arc<RunnerLink>>>,
    wake: Notify,
    operation: tokio::sync::Mutex<()>,
    submissions: RwLock<()>,
    placement: std::sync::Mutex<Option<switch::Placement>>,
    /// Cancelled while the user chose local; replaced by an explicit
    /// request for cloud, which `resume` then wakes the poll for.
    local: std::sync::Mutex<CancellationToken>,
    resume: Notify,
    /// What its HOST row shows, and the QUEUE tab says of it
    status: std::sync::Mutex<status::Shown>,
    /// What the QUEUE tab says of it changed
    changed: Notify,
    /// Where its supervisor's ladder is saved
    ladder_path: PathBuf,
    /// The hub's cloud build, when its node runs another
    outdated: std::sync::Mutex<Option<String>>,
    /// The builds it was linked with, once linked ([`update`])
    linked_build: std::sync::Mutex<Option<update::LinkedBuild>>,
    /// The hub's own cloud build wasn't known at the last check
    /// ([`update`])
    hub_build_unknown: AtomicBool,
    /// What its drain for an upgrade between entries says ([`update`])
    drain: std::sync::Mutex<update::Drain>,
    /// What puts its build before back when a new one fails probation
    rollback: Arc<dyn rollback::BuildRollback>,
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
    /// The hook of `repo`, on GitHub, when `AURA_QUEUE_RUNNER` isn't off
    /// and a boxd key is set; its lease signs in with `credentials`, as
    /// the hub's pushes do. `None` leaves the queue as it was: it lands on
    /// this computer.
    pub(super) async fn from_env(
        repo: &RepoPaths,
        credentials: Arc<dyn GitCredentials>,
    ) -> Option<Arc<Self>> {
        let mut config = QueueRunnerConfig::from_env().unwrap_or_else(|error| {
            warn!(%error, "Bad cloud runner settings; using fenced local placement");
            QueueRunnerConfig {
                enabled: false,
                ..QueueRunnerConfig::default()
            }
        });
        config.enabled &= boxd_key_set().await;
        let local = !switch::saved_cloud(repo).await.unwrap_or(config.enabled);
        // `enabled` picks the initial placement, not whether an explicit
        // start is allowed. All placements still use the same lease.
        config.enabled = true;
        let hook = Arc::new(Self::new(config, repo, Some(credentials)));
        if local {
            hook.local_token().cancel();
            hook.gate.store(true, Ordering::SeqCst);
            hook.show(|shown| shown.stopped(None));
        }
        host::register(&hook);
        Some(hook)
    }

    fn new(
        config: QueueRunnerConfig,
        repo: &RepoPaths,
        credentials: Option<Arc<dyn GitCredentials>>,
    ) -> Self {
        // Shut: merges wait for the runner, even before it is up.
        let local = local::requested(&repo.queue_dir());
        let gate = Arc::new(AtomicBool::new(local.is_cancelled()));
        let mut shown = status::Shown::new(repo_name(repo));
        if local.is_cancelled() {
            shown.stopped(None);
        }
        let mut lease = RemoteLease::new(
            repo.top.clone(),
            "origin",
            &hub_owner(repo),
            LeaseTimes::default(),
        )
        .with_takeover_gate(Arc::clone(&gate));
        if let Some(credentials) = credentials {
            lease = lease.with_git_credentials(credentials);
        }
        Self {
            key: host::repo_key(repo),
            config,
            lease: Arc::new(lease),
            gate,
            link: RwLock::new(None),
            wake: Notify::new(),
            placement: Default::default(),
            operation: Default::default(),
            submissions: Default::default(),
            local: std::sync::Mutex::new(local),
            resume: Notify::new(),
            status: std::sync::Mutex::new(shown),
            changed: Notify::new(),
            ladder_path: ladder::path_in(&repo.queue_dir()),
            outdated: std::sync::Mutex::default(),
            linked_build: std::sync::Mutex::default(),
            hub_build_unknown: AtomicBool::new(false),
            drain: std::sync::Mutex::default(),
            rollback: Arc::new(rollback::HubRollback),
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

    /// The step `facts` call for: `ladder` climbed, saved when it moved,
    /// and what the runner's rows say of it.
    fn climb(&self, facts: &supervisor::Facts, ladder: &mut Ladder) -> Action {
        let before = ladder.clone();
        let action = supervisor::decide(facts, ladder);
        if *ladder != before {
            ladder::save(&self.ladder_path, ladder);
        }
        if ladder.rejected.is_none() {
            self.show(|shown| shown.rejected(None));
        }
        let machine = lock(&self.status).machine();
        let runner = machine.map_or_else(
            || "The cloud runner".to_string(),
            |machine| format!("The cloud runner {machine}"),
        );
        match &action {
            Action::Recycle { why, attempt } => {
                warn!(%why, attempt, "The merge queue's runner is in trouble; recycling it");
                let note = format!(
                    "{runner}: {why}. Starting it afresh (try {attempt} of {}); if it still lands \
                     nothing, merges land on this computer.",
                    supervisor::RECYCLES
                );
                self.show(|shown| shown.troubled(Some(note)));
            }
            Action::HandBack { why } => {
                warn!(%why, "The merge queue's runner is still in trouble; handing the queue back to this computer");
            }
            Action::Upgrade => {
                info!("The merge queue's runner is idle or drained on another build; recycling it onto the hub's");
            }
            Action::Wait | Action::Drain if supervisor::trouble(facts, ladder).is_none() => {
                self.show(|shown| shown.troubled(None));
            }
            Action::Wait | Action::Drain | Action::RollBack { .. } => {}
        }
        action
    }

    /// Whether the runner the app handed back is tried again now:
    /// [`supervisor::CLOUD_AGAIN_AFTER`] on, with nothing waiting or
    /// running here and no lease held, so one owner lands at a time; or
    /// at once when the runner renewed its lease since, as the hand-back
    /// never reached it ([`supervisor::runner_kept_lease`]). Meanwhile the
    /// runs the hub mirrored that landed are settled. Shows it starting
    /// when it is.
    async fn may_return(&self, ladder: &mut Ladder, queue: &MergeQueue) -> bool {
        facts::settle_mirrored(queue).await;
        if self.runner_kept_lease(ladder).await {
            info!("The cloud runner still lands the merge queue after it was handed back here; following it again");
        } else if ladder.handed_back(chrono::Utc::now())
            || queue_busy(queue).await
            || self.lease.holds().await
        {
            return false;
        } else {
            info!("Trying the merge queue's cloud runner again after handing the queue back");
        }
        ladder.handed_back_at = None;
        ladder.handed_back_why = None;
        ladder::save(&self.ladder_path, ladder);
        self.gate.store(false, Ordering::SeqCst);
        self.show(status::Shown::resumed);
        true
    }

    /// One poll of `link`; who lands now.
    async fn poll(&self, link: &RunnerLink, job: &PollJob) -> LinkState {
        let poll = link.poll(POLL_PAGE).await;
        self.show(|shown| shown.heard(link.last_error()));
        scan_added(&poll.added, job).await;
        poll.state
    }

    /// Update the HOST row after a poll found `state` (`None`: no runner
    /// yet), reading the machine's state when the runner answered idle.
    async fn note(&self, state: Option<LinkState>, queue: &MergeQueue) {
        let busy = queue_busy(queue).await;
        let machine = lock(&self.status).machine();
        let asleep = match (state, machine, cloud()) {
            (Some(LinkState::Runner), Some(machine), Some(cloud)) if !busy => {
                status::is_asleep(cloud.fleet().provider().as_ref(), &machine).await
            }
            _ => false,
        };
        self.show(|shown| shown.observe(status::state_of(state, busy, asleep)));
    }

    /// How long until the next poll: [`BUSY_POLL`] while the hub's queue
    /// has entries waiting or running, else past the runner's idle time,
    /// so polls don't keep an idle runner awake; at most
    /// [`update::UNKNOWN_BUILD_POLL`] while the hub's own cloud build
    /// isn't known, so a runner on another is found soon.
    async fn pause(&self, queue: &MergeQueue) -> Duration {
        let pause = idle_pause(queue_busy(queue).await, &self.config);
        if self.hub_build_unknown.load(Ordering::SeqCst) {
            return pause.min(update::UNKNOWN_BUILD_POLL);
        }
        pause
    }
}

/// Tell the agents whose work overlaps an entry the runner had that the
/// hub's queue lacked, `added` to it.
async fn scan_added(added: &[aura_exec_merge_queue::EntryId], job: &PollJob) {
    for id in added {
        super::overlap::scan(&job.agents, &job.queue, &job.target.target(), id).await;
    }
}

/// Whether a boxd key is set, read now: a queue opened at start may come
/// before the integrations' first refresh. Without one no runner starts.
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

/// [`RunnerHook::pause`], pure.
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
