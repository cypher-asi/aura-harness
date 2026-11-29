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

/// One repo's runner, from the hub.
pub(super) struct RunnerHook {
    config: QueueRunnerConfig,
    lease: Arc<RemoteLease>,
    gate: Arc<AtomicBool>,
    link: RwLock<Option<Arc<RunnerLink>>>,
    /// The runner's machine, once started
    machine: std::sync::Mutex<Option<String>>,
    wake: Notify,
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
    /// the queue exactly as it was.
    pub(super) fn from_env(repo: &RepoPaths) -> Option<Arc<Self>> {
        let config = match QueueRunnerConfig::from_env() {
            Ok(config) if config.enabled => config,
            Ok(_) => return None,
            Err(error) => {
                warn!(%error, "The merge queue runner's settings are wrong; the hub runs the queue");
                return None;
            }
        };
        Some(Arc::new(Self::new(config, repo)))
    }

    fn new(config: QueueRunnerConfig, repo: &RepoPaths) -> Self {
        // The hub lands until its runner is up.
        let gate = Arc::new(AtomicBool::new(true));
        let lease = RemoteLease::new(
            repo.top.clone(),
            "origin",
            &hub_owner(repo),
            LeaseTimes::default(),
        )
        .with_takeover_gate(Arc::clone(&gate));
        Self {
            config,
            lease: Arc::new(lease),
            gate,
            link: RwLock::new(None),
            machine: std::sync::Mutex::new(None),
            wake: Notify::new(),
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

    /// Whether the hub's scan of GitHub's open PRs may run: only while
    /// the hub holds the landing lease (the runner scans otherwise).
    pub(super) async fn may_scan(&self) -> bool {
        self.lease.holds().await
    }

    /// Start the runner and poll it until `job.quit`.
    pub(super) async fn run(self: Arc<Self>, job: PollJob) {
        let mut tried: Option<Instant> = None;
        loop {
            let link = self.link.read().await.clone();
            let healthy = match link {
                Some(link) => self.poll(&link, &job).await,
                None => false,
            };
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

    /// One poll of `link`; whether the runner answered and lands.
    async fn poll(&self, link: &RunnerLink, job: &PollJob) -> bool {
        let poll = link.poll(POLL_PAGE).await;
        for id in &poll.added {
            super::overlap::scan(&job.agents, &job.queue, &job.target, id).await;
        }
        poll.state == LinkState::Runner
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
                *self
                    .machine
                    .lock()
                    .unwrap_or_else(std::sync::PoisonError::into_inner) =
                    Some(started.machine.name);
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
        let busy = queue
            .entries()
            .await
            .iter()
            .any(|entry| matches!(entry.status, MergeStatus::Queued | MergeStatus::Running));
        idle_pause(busy, &self.config)
    }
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
        let hook = RunnerHook::new(config, &repo);
        assert!(hook.gate.load(std::sync::atomic::Ordering::SeqCst));
        assert_eq!(hook.lease.owner(), hub_owner(&repo));
    }
}
