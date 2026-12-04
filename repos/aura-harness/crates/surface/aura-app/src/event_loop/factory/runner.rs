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
//!   `/cloud stop-runner`). The app stops one whose queue lands nothing
//!   while merges wait, after replacing it on its machine once ([`heal`]),
//!   or at once when its machine can't, and tries it again an hour later
//!   once this computer lands nothing.
//!
//! The poll runs every [`BUSY_POLL`] while entries wait or run, and
//! rarely when none does, so an idle runner can hibernate.
//!
//! [`CloudHub::start_queue_runner`]: aura_engine_cloud::hub::CloudHub::start_queue_runner

use crate::event_loop::channels::system::RunnerSays;
use crate::event_loop::subagents::AgentHub;
use aura_config::{QueueRunnerConfig, RunnerIdle};
use aura_engine_cloud::github::RepoRef;
use aura_engine_cloud::hub::queue_runner::StartedRunner;
use aura_engine_cloud::hub::CloudHub;
use aura_engine_cloud::BootReporter;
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
use tokio::sync::{Notify, RwLock};
use tokio_util::sync::CancellationToken;
use tracing::{info, warn};

mod heal;
mod host;
mod live;
mod status;

pub(crate) use host::{rows, stop_all, stoppable};

/// How often the runner is polled while entries wait or run.
pub(super) const BUSY_POLL: Duration = Duration::from_secs(15);
/// How long a failed start waits before it is tried again.
const RESTART_AFTER: Duration = Duration::from_secs(2 * 60);
/// Why the app stopped a runner, on its HOST row and QUEUE line.
const HANDED_BACK: &str = "it landed nothing for 15 minutes while merges waited";
/// Why, when its machine couldn't restart it in place.
const CANT_RESTART: &str =
    "it landed nothing for 5 minutes while merges waited, and its machine can't restart it";
/// Finished entries each poll mirrors.
const POLL_PAGE: usize = 100;

/// The cloud hub, once the app made one: the runner starts on it.
static CLOUD: std::sync::Mutex<Option<Arc<CloudHub>>> = std::sync::Mutex::new(None);

/// The app made its cloud hub: queues with the runner on start theirs,
/// those opened before it at once.
pub(crate) fn attach_cloud(hub: &Arc<CloudHub>) {
    *lock(&CLOUD) = Some(Arc::clone(hub));
    for hook in host::live_hooks() {
        hook.wake.notify_one();
    }
}

fn cloud() -> Option<Arc<CloudHub>> {
    lock(&CLOUD).clone()
}

/// One repo's runner, from the hub.
pub(super) struct RunnerHook {
    config: QueueRunnerConfig,
    lease: Arc<RemoteLease>,
    gate: Arc<AtomicBool>,
    link: RwLock<Option<Arc<RunnerLink>>>,
    wake: Notify,
    /// What its HOST row shows, and the QUEUE tab says of it
    status: std::sync::Mutex<status::Shown>,
    /// What the QUEUE tab says of it changed
    changed: Notify,
}

/// What the poll needs from the service.
pub(super) struct PollJob {
    pub(super) agents: Arc<AgentHub>,
    pub(super) queue: MergeQueue,
    pub(super) target: String,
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
        let config = match QueueRunnerConfig::from_env() {
            Ok(config) if config.enabled => config,
            Ok(_) => return None,
            Err(error) => {
                warn!(%error, "The merge queue runner's settings are wrong; the hub runs the queue");
                return None;
            }
        };
        if !boxd_key_set().await {
            info!(repo = %repo.top.display(), "No boxd key for a cloud runner: the merge queue lands on this computer");
            return None;
        }
        let hook = Arc::new(Self::new(config, repo, Some(credentials)));
        host::register(&hook);
        Some(hook)
    }

    fn new(
        config: QueueRunnerConfig,
        repo: &RepoPaths,
        credentials: Option<Arc<dyn GitCredentials>>,
    ) -> Self {
        // Shut: merges wait for the runner, even before it is up.
        let gate = Arc::new(AtomicBool::new(false));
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
            config,
            lease: Arc::new(lease),
            gate,
            link: RwLock::new(None),
            wake: Notify::new(),
            status: std::sync::Mutex::new(status::Shown::new(repo_name(repo))),
            changed: Notify::new(),
        }
    }

    /// The lease the hub's integrator lands with.
    pub(super) fn lease(&self) -> Arc<RemoteLease> {
        Arc::clone(&self.lease)
    }

    /// What the QUEUE tab says of the runner: where merges land, or why
    /// they wait.
    pub(super) fn line(&self) -> String {
        lock(&self.status).line()
    }

    /// What the runner's member row in MEMBERS says of it.
    pub(super) fn says(&self) -> RunnerSays {
        lock(&self.status).says()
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
        let link = self.link.read().await.clone();
        let enqueued = match link {
            Some(link) => link.forward(request).await,
            None => queue.enqueue(request).await,
        };
        self.wake.notify_one();
        enqueued
    }

    /// A change by hand: through the runner when it is up (the hub's
    /// queue too, so the tab shows it), else in the hub's queue alone.
    pub(super) async fn act(
        &self,
        queue: &MergeQueue,
        action: aura_exec_merge_queue::QueueAction,
        by: &str,
    ) -> Result<aura_exec_merge_queue::runner::ActAnswer, QueueError> {
        let link = self.link.read().await.clone();
        let done = match link {
            Some(link) => link.act(action, by).await,
            None => queue.act(action, by).await,
        };
        self.wake.notify_one();
        done
    }

    /// Whether the hub's scan of GitHub's open PRs may run: only while
    /// the hub holds the landing lease (the runner scans otherwise).
    pub(super) async fn may_scan(&self) -> bool {
        self.lease.holds().await
    }

    /// Start the runner and poll it until `job.quit`, or until the user
    /// stops it. One the app stopped ([`heal`]) is tried again later.
    pub(super) async fn run(self: Arc<Self>, job: PollJob) {
        let mut tried: Option<Instant> = None;
        let opened = Instant::now();
        let mut heal = heal::Heal::default();
        let mut handed_back = Instant::now();
        loop {
            if lock(&self.status).is_stopped() {
                if !lock(&self.status).stopped_by_app() {
                    return;
                }
                if !self.may_return(handed_back, &job.queue).await {
                    tokio::select! {
                        () = job.quit.cancelled() => return,
                        () = tokio::time::sleep(BUSY_POLL * 4) => continue,
                    }
                }
                tried = None;
            }
            let link = self.link.read().await.clone();
            let state = match link {
                Some(link) => Some(self.poll(&link, &job).await),
                None => None,
            };
            let healthy = state == Some(LinkState::Runner);
            self.note(state, &job.queue).await;
            let mut step = self.heal_step(&mut heal, state, &job.queue).await;
            let mut why = HANDED_BACK;
            if step == heal::Step::Restart && healthy {
                step = self.restart(&mut heal).await;
                why = CANT_RESTART;
            }
            if step == heal::Step::HandBack {
                handed_back = Instant::now();
                self.stop_because(Some(why)).await;
                continue;
            }
            if !healthy && tried.is_none_or(|at| at.elapsed() >= RESTART_AFTER) {
                self.try_start(&job, &mut tried, opened).await;
            }
            let pause = self.pause(&job.queue).await;
            tokio::select! {
                () = job.quit.cancelled() => return,
                () = self.wake.notified() => {}
                () = tokio::time::sleep(pause) => {}
            }
        }
    }

    /// Start the runner on the cloud hub, `tried` now. Without the hub
    /// nothing is tried yet: attaching it wakes the poll ([`attach_cloud`]).
    /// One long in coming since the queue `opened` may never come, so the
    /// user is told.
    async fn try_start(&self, job: &PollJob, tried: &mut Option<Instant>, opened: Instant) {
        match cloud() {
            Some(cloud) => {
                *tried = Some(Instant::now());
                self.connect(&cloud, job).await;
            }
            None if opened.elapsed() >= RESTART_AFTER => self.show(status::Shown::start_failed),
            None => {}
        }
    }

    /// One poll of `link`; who lands now.
    async fn poll(&self, link: &RunnerLink, job: &PollJob) -> LinkState {
        let poll = link.poll(POLL_PAGE).await;
        self.show(|shown| shown.heard(link.last_error()));
        for id in &poll.added {
            super::overlap::scan(&job.agents, &job.queue, &job.target, id).await;
        }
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

    /// Start (or wake and claim again) the runner on `cloud`, and link
    /// the hub's queue to it. A failure is logged and shown on its row;
    /// merges wait for the next try, and an old link keeps polling.
    async fn connect(&self, cloud: &Arc<CloudHub>, job: &PollJob) {
        let Some(slug) = aura_exec_merge_queue::forge::origin_slug(&job.top).await else {
            warn!(repo = %job.top.display(), "The merge queue runner needs a repo on GitHub; merges wait");
            self.show(status::Shown::start_failed);
            return;
        };
        let repo = RepoRef {
            owner: slug.owner,
            name: slug.name,
        };
        let boot = BootReporter::none();
        match cloud
            .start_queue_runner(&repo, &job.target, &self.config, &boot)
            .await
        {
            Ok(started) => self.link_to(cloud, started, job).await,
            Err(error) => {
                warn!(%error, "Could not start the merge queue runner; merges wait for the next try");
                self.show(|shown| shown.failed_start(&error.to_string()));
            }
        }
    }

    /// Link the hub's queue to the runner that just `started`. One the
    /// user stopped while it started is stopped again.
    async fn link_to(&self, cloud: &Arc<CloudHub>, started: StartedRunner, job: &PollJob) {
        info!(machine = %started.machine.name, size = %started.size, "The merge queue lands on its cloud runner");
        let agents = Arc::clone(&job.agents);
        let fill = Arc::new(move |origin: &Origin| fill_origin(&agents, origin));
        let link = RunnerLink::new(
            Arc::new(started.client),
            job.queue.clone(),
            Arc::clone(&self.lease),
            Arc::clone(&self.gate),
        )
        .without_fallback()
        .with_origins(fill);
        let link = Arc::new(link);
        let machine = started.machine.name;
        // Checked and linked under the link's lock, which a stop takes
        // too: a stop either finds this link or is seen here.
        let mut slot = self.link.write().await;
        if lock(&self.status).is_stopped() {
            drop(slot);
            let said = host::stop_runner(cloud, &link, &machine).await;
            info!(%said, "The merge queue runner was stopped while it started");
            return;
        }
        let rates = aura_engine_cloud::cost::CostModel::from_config(cloud.config())
            .rates()
            .clone();
        self.show(|shown| shown.started(machine, started.size, &rates));
        *slot = Some(link);
        drop(slot);
        // Poll at once: a runner on a new machine has none of the hub's
        // queue yet, its hold by hand included.
        self.wake.notify_one();
    }

    /// How long until the next poll: [`BUSY_POLL`] while the hub's queue
    /// has entries waiting or running, else past the runner's idle time,
    /// so polls don't keep an idle runner awake.
    async fn pause(&self, queue: &MergeQueue) -> Duration {
        idle_pause(queue_busy(queue).await, &self.config)
    }

    /// Stop the runner: hand the queue and the lease back to the hub and
    /// hibernate its machine; merges land on this computer from then on.
    /// Says how it went.
    pub(super) async fn stop(&self) -> String {
        self.stop_because(None).await
    }

    /// [`Self::stop`], by the user or (`why`) by the app.
    async fn stop_because(&self, why: Option<&str>) -> String {
        let link = {
            let mut slot = self.link.write().await;
            self.show(|shown| shown.stopped(why));
            slot.take()
        };
        self.wake.notify_one();
        let machine = lock(&self.status).machine();
        let (Some(link), Some(machine), Some(cloud)) = (link, machine, cloud()) else {
            // No runner was linked: nothing holds the queue back now.
            self.gate.store(true, Ordering::SeqCst);
            return "No merge queue runner runs now; merges land on this computer.".to_string();
        };
        host::stop_runner(&cloud, &link, &machine).await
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
fn repo_name(repo: &RepoPaths) -> String {
    repo.top.file_name().map_or_else(
        || repo.top.display().to_string(),
        |name| name.to_string_lossy().into_owned(),
    )
}

/// Who the hub holds the lease as: `hub:` and a tag of the repo's place
/// here, the same across restarts.
fn hub_owner(repo: &RepoPaths) -> String {
    use std::hash::{Hash, Hasher};
    let mut hasher = std::collections::hash_map::DefaultHasher::new();
    repo.common.hash(&mut hasher);
    format!("hub:{:08x}", hasher.finish() & 0xffff_ffff)
}

#[cfg(test)]
mod tests;
