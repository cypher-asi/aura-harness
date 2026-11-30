//! The merge queue's cloud runner, from the hub's side
//! (`docs/merge-queue-runner.md` §4, §6), behind `AURA_QUEUE_RUNNER`.
//!
//! - The hub lands as always until its runner is up: its lease's
//!   takeover gate starts open.
//! - Once the cloud hub is there, the runner is started on its machine
//!   ([`CloudHub::start_queue_runner`]); from then on every push goes to
//!   the hub's queue first, as its journal, and on to the runner
//!   ([`RunnerLink::forward`]), and a poll mirrors the runner's queue into
//!   the hub's, so the Queue tab, the agents' notices and the
//!   broken-target reports read the hub's queue as always.
//! - A runner that misses three polls opens the gate: the hub lands once
//!   the runner's lease expired. A runner that answers again gets the
//!   queue and the lease back. One landing owner at a time, always.
//!
//! The poll runs every [`BUSY_POLL`] while entries wait or run, and
//! rarely when none does, so an idle runner can hibernate.
//!
//! [`CloudHub::start_queue_runner`]: aura_engine_cloud::hub::CloudHub::start_queue_runner

use crate::event_loop::subagents::AgentHub;
use aura_config::{QueueRunnerConfig, RunnerIdle};
use aura_engine_cloud::github::RepoRef;
use aura_engine_cloud::hub::CloudHub;
use aura_engine_cloud::BootReporter;
use aura_exec_merge_queue::credentials::GitCredentials;
use aura_exec_merge_queue::lease::{LeaseTimes, RemoteLease};
use aura_exec_merge_queue::runner::{LinkState, RunnerLink};
use aura_exec_merge_queue::{
    Enqueued, MergeQueue, MergeRequest, MergeStatus, Origin, QueueError, RepoPaths,
};
use std::path::PathBuf;
use std::sync::atomic::AtomicBool;
use std::sync::Arc;
use std::time::{Duration, Instant};
use tokio::sync::{Notify, RwLock};
use tokio_util::sync::CancellationToken;
use tracing::{info, warn};

mod status;

/// How often the runner is polled while entries wait or run.
pub(super) const BUSY_POLL: Duration = Duration::from_secs(15);
/// How long a failed start waits before it is tried again.
const RESTART_AFTER: Duration = Duration::from_secs(2 * 60);
/// Finished entries each poll mirrors.
const POLL_PAGE: usize = 100;

/// The cloud hub, once the app made one: the runner starts on it.
static CLOUD: std::sync::Mutex<Option<Arc<CloudHub>>> = std::sync::Mutex::new(None);

/// The app made its cloud hub: queues with the runner on start theirs.
pub(crate) fn attach_cloud(hub: &Arc<CloudHub>) {
    *CLOUD
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner) = Some(Arc::clone(hub));
}

fn cloud() -> Option<Arc<CloudHub>> {
    CLOUD
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner)
        .clone()
}

/// Every repo's runner hook, for the HOST tab's rows and its Stop button.
static HOOKS: std::sync::Mutex<Vec<std::sync::Weak<RunnerHook>>> =
    std::sync::Mutex::new(Vec::new());

/// One repo's runner, from the hub.
pub(super) struct RunnerHook {
    config: QueueRunnerConfig,
    lease: Arc<RemoteLease>,
    gate: Arc<AtomicBool>,
    link: RwLock<Option<Arc<RunnerLink>>>,
    wake: Notify,
    /// What its HOST row shows
    status: std::sync::Mutex<status::Shown>,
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
    /// The hook of `repo`, when `AURA_QUEUE_RUNNER` is on; `None` leaves
    /// the queue exactly as it was. Its lease signs in with `credentials`
    /// when given, as the hub's pushes do.
    pub(super) fn from_env(
        repo: &RepoPaths,
        credentials: Option<Arc<dyn GitCredentials>>,
    ) -> Option<Arc<Self>> {
        let config = match QueueRunnerConfig::from_env() {
            Ok(config) if config.enabled => config,
            Ok(_) => return None,
            Err(error) => {
                warn!(%error, "The merge queue runner's settings are wrong; the hub runs the queue");
                return None;
            }
        };
        let hook = Arc::new(Self::new(config, repo, credentials));
        lock(&HOOKS).push(Arc::downgrade(&hook));
        Some(hook)
    }

    fn new(
        config: QueueRunnerConfig,
        repo: &RepoPaths,
        credentials: Option<Arc<dyn GitCredentials>>,
    ) -> Self {
        // The hub lands until its runner is up.
        let gate = Arc::new(AtomicBool::new(true));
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
        }
    }

    /// The lease the hub's integrator lands with.
    pub(super) fn lease(&self) -> Arc<RemoteLease> {
        Arc::clone(&self.lease)
    }

    /// Queue `request`: through the runner when it is up, else in the
    /// hub's queue alone, which lands it.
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

    /// Start the runner and poll it until `job.quit`.
    pub(super) async fn run(self: Arc<Self>, job: PollJob) {
        let mut tried: Option<Instant> = None;
        loop {
            if lock(&self.status).is_stopped() {
                return;
            }
            let link = self.link.read().await.clone();
            let state = match link {
                Some(link) => Some(self.poll(&link, &job).await),
                None => None,
            };
            let healthy = state == Some(LinkState::Runner);
            self.note(state, &job.queue).await;
            if !healthy && tried.is_none_or(|at| at.elapsed() >= RESTART_AFTER) {
                tried = Some(Instant::now());
                self.connect(&job).await;
            }
            let pause = self.pause(&job.queue).await;
            tokio::select! {
                () = job.quit.cancelled() => return,
                () = self.wake.notified() => {}
                () = tokio::time::sleep(pause) => {}
            }
        }
    }

    /// One poll of `link`; who lands now.
    async fn poll(&self, link: &RunnerLink, job: &PollJob) -> LinkState {
        let poll = link.poll(POLL_PAGE).await;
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
        lock(&self.status).observe(status::state_of(state, busy, asleep));
    }

    /// Start (or wake and claim again) the runner, and link the hub's
    /// queue to it. A failure is logged and leaves things as they were:
    /// the hub lands, or the old link keeps counting misses.
    async fn connect(&self, job: &PollJob) {
        let Some(cloud) = cloud() else {
            return;
        };
        let Some(slug) = aura_exec_merge_queue::forge::origin_slug(&job.top).await else {
            warn!(repo = %job.top.display(), "The merge queue runner needs a repo on GitHub; the hub runs the queue");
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
            Ok(started) => {
                info!(machine = %started.machine.name, size = %started.size, "The merge queue lands on its cloud runner");
                let agents = Arc::clone(&job.agents);
                let fill = Arc::new(move |origin: &Origin| fill_origin(&agents, origin));
                let link = RunnerLink::new(
                    Arc::new(started.client),
                    job.queue.clone(),
                    Arc::clone(&self.lease),
                    Arc::clone(&self.gate),
                )
                .with_origins(fill);
                *self.link.write().await = Some(Arc::new(link));
                // Poll at once: a runner on a new machine has none of the
                // hub's queue yet, its hold by hand included.
                self.wake.notify_one();
                let rates = aura_engine_cloud::cost::CostModel::from_config(cloud.config())
                    .rates()
                    .clone();
                lock(&self.status).started(started.machine.name, started.size, &rates);
            }
            Err(error) => {
                warn!(%error, "Could not start the merge queue runner; the hub keeps the queue");
            }
        }
    }

    /// How long until the next poll: [`BUSY_POLL`] while the hub's queue
    /// has entries waiting or running, else past the runner's idle time,
    /// so polls don't keep an idle runner awake.
    async fn pause(&self, queue: &MergeQueue) -> Duration {
        idle_pause(queue_busy(queue).await, &self.config)
    }

    /// Stop the runner: hand the queue and the lease back to the hub and
    /// hibernate its machine. Says how it went.
    pub(super) async fn stop(&self) -> String {
        let link = self.link.write().await.take();
        let machine = lock(&self.status).machine();
        lock(&self.status).stopped();
        self.wake.notify_one();
        let (Some(link), Some(machine), Some(cloud)) = (link, machine, cloud()) else {
            // No runner landed: the gate is open and the hub lands.
            self.gate.store(true, std::sync::atomic::Ordering::SeqCst);
            return "The merge queue runner never started; the hub keeps the queue.".to_string();
        };
        let provider = cloud.fleet().provider();
        let stopped =
            aura_engine_cloud::queue_runner::status::stop(provider.as_ref(), &link, &machine).await;
        match stopped {
            Ok(stopped) => match stopped.handback {
                None => format!(
                    "Stopped the merge queue runner {machine}: the hub lands, and the machine hibernates."
                ),
                Some(why) => {
                    format!("Stopped the merge queue runner {machine} ({why}); it hibernates.")
                }
            },
            Err(error) => format!(
                "The hub took the merge queue back, but {machine} could not be hibernated: {error}"
            ),
        }
    }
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

fn live_hooks() -> Vec<Arc<RunnerHook>> {
    let mut hooks = lock(&HOOKS);
    hooks.retain(|hook| hook.strong_count() > 0);
    hooks.iter().filter_map(std::sync::Weak::upgrade).collect()
}

/// The HOST tab's runner rows.
pub(crate) fn rows() -> Vec<aura_ui::host::RunnerRow> {
    live_hooks()
        .iter()
        .map(|hook| lock(&hook.status).row())
        .collect()
}

/// Whether a runner may be stopped now (the HOST tab's Stop button).
pub(crate) fn stoppable() -> bool {
    live_hooks()
        .iter()
        .any(|hook| !lock(&hook.status).is_stopped())
}

/// Stop every runner (the Stop button); what to tell the user.
pub(crate) async fn stop_all() -> String {
    let hooks = live_hooks();
    if hooks.is_empty() {
        return "No merge queue runner runs; the hub lands.".to_string();
    }
    let mut said = Vec::new();
    for hook in hooks {
        said.push(hook.stop().await);
    }
    said.join(" ")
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
mod tests {
    use super::*;

    #[test]
    fn an_idle_runner_is_polled_less_often_than_it_takes_to_fall_asleep() {
        let config = QueueRunnerConfig {
            enabled: true,
            ..QueueRunnerConfig::default()
        };
        assert_eq!(idle_pause(true, &config), BUSY_POLL);
        assert!(idle_pause(false, &config) > Duration::from_secs(config.idle_secs));
        let awake = QueueRunnerConfig {
            idle: RunnerIdle::Awake,
            ..config
        };
        assert_eq!(idle_pause(false, &awake), Duration::from_secs(60));
    }

    #[test]
    fn the_hub_lands_until_its_runner_is_up() {
        let dir = std::env::temp_dir();
        let repo = RepoPaths::new(dir.clone(), dir.join(".git"), &dir.join("w"));
        let config = QueueRunnerConfig {
            enabled: true,
            ..QueueRunnerConfig::default()
        };
        let hook = RunnerHook::new(config, &repo, None);
        assert!(hook.gate.load(std::sync::atomic::Ordering::SeqCst));
        assert_eq!(hook.lease.owner(), hub_owner(&repo));
    }
}
