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
//!   and nothing else.
//! - Shutdown waits for them only until its own deadline; one still
//!   ending then is left, and its run is charged at the next start as
//!   before.

use super::{QueueService, RepoQueue, SERVICE};
use crate::event_loop::subagents::lock;
use aura_exec_merge_queue::MergeQueue;
use std::sync::{Arc, Mutex};
use tokio::task::JoinHandle;
use tokio::time::Instant;
use tokio_util::sync::CancellationToken;
use tracing::{info, warn};

/// The processors of the app's queues, and the token that stops them.
pub(super) struct Processors {
    stopping: CancellationToken,
    running: Mutex<Vec<JoinHandle<()>>>,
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
    pub(super) fn spawn(&self, queue: MergeQueue) {
        let cancel = self.stopping.clone();
        let task = tokio::spawn(async move { queue.run(cancel).await });
        lock(&self.running).push(task);
    }

    /// Stop every processor and wait for them until `deadline`. Returns
    /// how many hadn't ended by then.
    pub(super) async fn stop(&self, deadline: Instant) -> usize {
        self.stopping.cancel();
        let tasks = std::mem::take(&mut *lock(&self.running));
        let mut left = 0;
        for task in tasks {
            if tokio::time::timeout_at(deadline, task).await.is_err() {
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
    /// with no processor (`docs/aura-in-the-cloud.md` P8).
    pub(super) fn spawn_processor(self: &Arc<Self>, repo_queue: &Arc<RepoQueue>) {
        let queue = repo_queue.queue.clone();
        let events = queue.subscribe();
        match &repo_queue.runner {
            // Landing runs a project's build and tests: agent-written code,
            // which never runs next to a cloud hub's keys.
            _ if self.hub.is_cloud_hub() => {
                info!(repo = %repo_queue.queue.repo().common.display(), "A cloud hub starts no merge queue processor");
            }
            None => self.processors.spawn(queue),
            Some(runner) => {
                let service = Arc::clone(self);
                runner.start_processor_when_local(Box::new(move || {
                    service.processors.spawn(queue);
                }));
            }
        }
        tokio::spawn(Arc::clone(self).watch(Arc::clone(repo_queue), events));
        self.spawn_feed(repo_queue);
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
        processors.spawn(queue.clone());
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
}
