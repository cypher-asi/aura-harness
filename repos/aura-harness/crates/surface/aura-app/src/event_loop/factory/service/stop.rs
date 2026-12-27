//! Starting this app's queue processors where merges land here, and
//! stopping them as it quits: a planned stop, so
//! the run under way goes back uncharged
//! (`aura_exec_merge_queue::processor::stop`) instead of being dropped
//! with the runtime and counted as a crash at the next start.
//!
//! ## Invariants
//!
//! - Each processor runs on a token of its own, a child of the app's
//!   quit token: cancelling it at shutdown or quit stops every processor
//!   and nothing else. A user moving merges to the cloud can stop one
//!   repo's processor the same planned way and start it again
//!   ([`Processors::restart`]), so its run waits for the cloud runner.
//! - Shutdown waits for them only until its own deadline; one still
//!   ending then is left, and its run is charged at the next start as
//!   before.

use super::{QueueService, RepoQueue, SERVICE};
use crate::event_loop::subagents::lock;
use aura_exec_merge_queue::{lease::RemoteLease, MergeQueue};
use std::sync::{Arc, Mutex};
use std::time::Duration;
use tokio::task::JoinHandle;
use tokio::time::Instant;
use tokio_util::sync::CancellationToken;
use tracing::{info, warn};

/// Longest [`Processors::restart`] waits for a processor's planned stop:
/// past the grace its git work gets (`aura_exec_merge_queue`'s
/// `STOP_GRACE`, 20 s).
const RESTART_WAIT: Duration = Duration::from_secs(45);

/// A queue's processor while it runs.
struct Running {
    queue: MergeQueue,
    /// A child of [`Processors::stopping`], stopping this one alone
    cancel: CancellationToken,
    task: JoinHandle<()>,
    lease: Option<Arc<RemoteLease>>,
}

/// The processors of the app's queues, and the token that stops them.
pub(super) struct Processors {
    stopping: CancellationToken,
    running: Mutex<Vec<Running>>,
}

impl Processors {
    /// None running yet; stopped with `quit` too.
    pub(super) fn new(quit: &CancellationToken) -> Self {
        Self {
            stopping: quit.child_token(),
            running: Mutex::default(),
        }
    }

    /// Run `queue`'s processor until the processors stop.
    pub(super) fn spawn(&self, queue: MergeQueue, lease: Option<Arc<RemoteLease>>) {
        let cancel = self.stopping.child_token();
        let task = tokio::spawn({
            let (queue, cancel) = (queue.clone(), cancel.clone());
            let shutdown = self.stopping.clone();
            let lease = lease.clone();
            async move {
                match lease {
                    Some(lease) => queue.run_desktop(cancel, shutdown, lease).await,
                    None => queue.run(cancel).await,
                }
            }
        });
        lock(&self.running).push(Running {
            queue,
            cancel,
            task,
            lease,
        });
    }

    /// Stop `queue`'s processor as a planned stop, so the run under way
    /// goes back uncharged, and start it again. Returns whether one ran
    /// and had stopped within [`RESTART_WAIT`]; one still stopping then
    /// is left to end, and none is started beside it.
    pub(super) async fn restart(&self, queue: &MergeQueue) -> bool {
        let common = &queue.repo().common;
        let found = {
            let mut running = lock(&self.running);
            let at = (running.iter()).position(|r| &r.queue.repo().common == common);
            at.map(|at| running.remove(at))
        };
        let Some(Running {
            queue,
            cancel,
            task,
            lease,
        }) = found
        else {
            return false;
        };
        cancel.cancel();
        if tokio::time::timeout(RESTART_WAIT, task).await.is_err() {
            warn!(repo = %common.display(), "A merge queue processor didn't stop in time");
            return false;
        }
        if !self.stopping.is_cancelled() {
            self.spawn(queue, lease);
        }
        true
    }

    /// Stop every processor and wait for them until `deadline`. Returns
    /// how many hadn't ended by then.
    pub(super) async fn stop(&self, deadline: Instant) -> usize {
        self.stopping.cancel();
        let tasks = std::mem::take(&mut *lock(&self.running));
        let mut left = 0;
        for Running { mut task, .. } in tasks {
            if tokio::time::timeout_at(deadline, &mut task).await.is_err() {
                task.abort();
                left += 1;
            }
        }
        left
    }
}

impl QueueService {
    /// Follow `repo_queue` into the QUEUE tabs and back to the agents, and
    /// run its processor where merges land here: at once for a repo with
    /// no cloud runner (no GitHub, no boxd key, the runner off), and for
    /// one with a runner only once the user lands merges here. While the
    /// runner owns the queue the hub's queue is a view of the runner's,
    /// with no processor (`docs/aura-in-the-cloud.md` P8). A cloud hub runs
    /// none (P6a).
    pub(super) fn spawn_processor(self: &Arc<Self>, repo_queue: &Arc<RepoQueue>) {
        let queue = repo_queue.queue.clone();
        let events = queue.subscribe();
        match (processor_for(self.hub.is_cloud_hub()), &repo_queue.runner) {
            (Processor::Never, _) => {
                let repo = repo_queue.queue.repo().common.display().to_string();
                info!(%repo, "A cloud hub starts no merge queue processor");
            }
            (Processor::Here, None) => self.processors.spawn(queue, None),
            (Processor::Here, Some(runner)) => {
                let service = Arc::clone(self);
                let lease = runner.lease();
                runner.start_processor_when_local(Box::new(move || {
                    service.processors.spawn(queue, Some(lease));
                }));
            }
        }
        tokio::spawn(Arc::clone(self).watch(Arc::clone(repo_queue), events));
        self.spawn_feed(repo_queue);
    }
}

/// Why merges can't land on this hub by the user's choice, or `None`
/// when they can: a cloud hub lands none itself (`docs/aura-in-the-cloud.md`
/// P6a).
pub(crate) fn refuse_local_landing() -> Option<&'static str> {
    let service = SERVICE.get()?;
    service
        .hub
        .is_cloud_hub()
        .then_some(crate::hub_mode::LANDS_NOTHING)
}

/// Whether a hub runs merge queue processors at all.
#[derive(Debug, PartialEq, Eq)]
enum Processor {
    /// Here: at once for a repo with no cloud runner, else once the user
    /// lands merges here
    Here,
    /// Never: a cloud hub lands nothing itself, because landing runs a
    /// project's build and tests, which are agent-written code
    /// (`docs/aura-in-the-cloud.md` P6a)
    Never,
}

/// Whether a hub runs processors, given whether it is a cloud hub.
fn processor_for(cloud_hub: bool) -> Processor {
    if cloud_hub {
        Processor::Never
    } else {
        Processor::Here
    }
}

/// Stop the merge queues' processors as the app quits, waiting for them
/// until `deadline`; their runs wait again, uncharged.
pub(crate) async fn stop_processors(deadline: Instant) {
    let Some(service) = SERVICE.get() else {
        return;
    };
    match service.processors.stop(deadline).await {
        0 => info!("The merge queue processors stopped"),
        left => warn!(left, "Quitting before every merge queue processor stopped"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use aura_exec_merge_queue::{
        Integrator, Limits, MergeEntry, MergeRequest, MergeStatus, Origin, QueuedPush, RepoPaths,
        RunOutcome,
    };
    use std::sync::Arc;
    use std::time::Duration;

    /// Never finishes, like a check still running at quit.
    struct Hangs;

    #[async_trait::async_trait]
    impl Integrator for Hangs {
        async fn integrate(&self, _entry: &MergeEntry) -> RunOutcome {
            std::future::pending().await
        }
    }

    #[test]
    fn a_cloud_hub_runs_no_processor_and_a_local_hub_does() {
        assert_eq!(processor_for(true), Processor::Never);
        assert_eq!(processor_for(false), Processor::Here);
    }

    #[tokio::test]
    async fn quitting_mid_run_puts_the_run_back_uncharged() {
        let dir = tempfile::tempdir().unwrap();
        let top = dir.path().to_path_buf();
        let repo = RepoPaths::new(top.clone(), top.join(".git"), &top.join("work"));
        let queue = MergeQueue::open(repo, Arc::new(Hangs), Limits::default())
            .await
            .unwrap();
        let request = MergeRequest {
            push: QueuedPush {
                branch: "aura/a".to_string(),
                head: "h-a".to_string(),
                remote: None,
            },
            origin: Origin::default(),
        };
        queue.enqueue(request).await.unwrap();
        let processors = Processors::new(&CancellationToken::new());
        processors.spawn(queue.clone(), None);
        let deadline = Instant::now() + Duration::from_secs(10);
        while queue.entries().await[0].status != MergeStatus::Running {
            assert!(Instant::now() < deadline, "the run never started");
            tokio::time::sleep(Duration::from_millis(10)).await;
        }

        let left = processors
            .stop(Instant::now() + Duration::from_secs(5))
            .await;

        assert_eq!(left, 0);
        let entry = &queue.entries().await[0];
        assert_eq!((entry.status, entry.attempts), (MergeStatus::Queued, 0));
    }

    #[tokio::test]
    async fn a_restart_puts_the_run_back_and_a_held_queue_stays_still() {
        let dir = tempfile::tempdir().unwrap();
        let top = dir.path().to_path_buf();
        let repo = RepoPaths::new(top.clone(), top.join(".git"), &top.join("work"));
        let queue = MergeQueue::open(repo, Arc::new(Hangs), Limits::default())
            .await
            .unwrap();
        let request = MergeRequest {
            push: QueuedPush {
                branch: "aura/a".to_string(),
                head: "h-a".to_string(),
                remote: None,
            },
            origin: Origin::default(),
        };
        queue.enqueue(request).await.unwrap();
        let processors = Processors::new(&CancellationToken::new());
        processors.spawn(queue.clone(), None);
        let deadline = Instant::now() + Duration::from_secs(10);
        while queue.entries().await[0].status != MergeStatus::Running {
            assert!(Instant::now() < deadline, "the run never started");
            tokio::time::sleep(Duration::from_millis(10)).await;
        }

        assert!(
            !queue.drain_for(Duration::from_secs(60)),
            "a run is under way"
        );
        assert!(processors.restart(&queue).await);

        assert!(queue.drained(), "the processor started again holds still");
        let entry = &queue.entries().await[0];
        assert_eq!((entry.status, entry.attempts), (MergeStatus::Queued, 0));
        assert_eq!(
            lock(&processors.running).len(),
            1,
            "one processor runs again"
        );
        assert_eq!(
            processors
                .stop(Instant::now() + Duration::from_secs(5))
                .await,
            0
        );
    }
}
