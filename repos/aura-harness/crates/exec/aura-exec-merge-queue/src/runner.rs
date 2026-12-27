//! A queue runner: one repo's queue on a machine of its own (the cloud
//! runner, `docs/merge-queue-runner.md` §3), with the landing lease and a
//! build cache that outlives every entry, worktree and restart.
//!
//! The runner is transport-free: the node serves it over HTTP
//! (`/v1/queue/*`), the hub talks to it through its node client, and both
//! speak the wire types here.
//!
//! ## Invariants
//!
//! - It lands only while it holds the repo's landing lease
//!   ([`crate::lease`]); a hub that took the lease over makes its pushes
//!   bounce, and it only serves reads until it holds the lease again.
//! - Its queue file, work folder and cache live under `work`, on the
//!   machine's persistent disk: a restart recovers the queue as the hub's
//!   does, and the next build starts warm.
//! - A start ends within [`START_LIMIT`], so the node's queue routes,
//!   which wait for it, never hang on it.

use crate::entry::MergeRequest;
use crate::error::QueueError;
use crate::forge::Forge;
use crate::lease::{LeaseRecord, LeaseTimes, RemoteLease};
use crate::processor::MergeQueue;
use std::path::PathBuf;
use std::sync::Arc;
use tokio::sync::Mutex;
use tokio::task::JoinHandle;
use tokio_util::sync::CancellationToken;

mod act;
mod api;
mod intake;
mod link;
pub mod local;
mod preship;
mod saved;
mod scan;
mod seed;
mod start;
mod wire;

pub use api::RunnerApi;
pub use intake::{BranchIntake, IntakeReport, BRANCH_INTAKE_EVERY};
pub use link::{LastMirror, LinkState, Poll, PreshipAsk, RunnerLink, StopError, PRESHIP_POLL};
pub use preship::{
    PreshipJob, PreshipRequest, PreshipState, PRESHIP_LIMIT, PRESHIP_REFS, PRESHIP_SLOTS,
    SCRATCH_TTL,
};
pub use scan::RUNNER_SCAN_EVERY;
pub use wire::{
    ActAnswer, ActRequest, CheckConfinement, DrainRequest, EnqueueAnswer, EnqueueRequest,
    FilesRecord, Handoff, RunnerError, RunnerPage, RunnerSpec,
};

/// Finished entries a released runner hands back.
const RELEASE_PAGE: usize = 500;
/// Newest runs each page carries ([`RunnerPage::recent_runs`]).
const PAGE_RUNS: usize = 20;
/// Longest a stop waits for the processor to end before it aborts it.
const STOP_WAIT: std::time::Duration = std::time::Duration::from_secs(30);
/// Longest a runner's start may take ([`QueueRunner::start_within`]): a
/// restart is then at most [`STOP_WAIT`] plus this, inside the hub's two
/// minutes for it.
pub const START_LIMIT: std::time::Duration = std::time::Duration::from_secs(60);

/// One repo's queue, run with the landing lease and a lasting cache.
pub struct QueueRunner {
    spec: RunnerSpec,
    cache: PathBuf,
    queue: MergeQueue,
    lease: Arc<RemoteLease>,
    /// Where it lands through PRs, and how long its lease lasts: what a
    /// restart starts with again
    forge: Option<Arc<dyn Forge>>,
    times: LeaseTimes,
    cancel: CancellationToken,
    task: Mutex<Option<JoinHandle<()>>>,
    /// Its pre-ship checks ([`preship`])
    preship: Arc<preship::PreshipJobs>,
}

impl std::fmt::Debug for QueueRunner {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("QueueRunner")
            .field("spec", &self.spec)
            .finish_non_exhaustive()
    }
}

impl QueueRunner {
    /// What it runs.
    #[must_use]
    pub fn spec(&self) -> &RunnerSpec {
        &self.spec
    }

    /// Its queue.
    #[must_use]
    pub fn queue(&self) -> &MergeQueue {
        &self.queue
    }

    /// This runner's live lease only if its exact held commit is still
    /// current on the remote. Never claims or renews a lease.
    ///
    /// # Errors
    /// The remote couldn't be read.
    pub async fn confirmed_lease(&self) -> Result<Option<LeaseRecord>, QueueError> {
        self.lease.confirmed().await
    }

    /// The first pinned page after transfer can beat the standby processor's
    /// next poll. Wake that processor for one normal claim, never claim from
    /// the request or treat the notification as proof of ownership.
    pub async fn wake_for_transfer(&self, epoch: u64) {
        if let Some(claimed) = self.lease.pending_transfer(epoch).await {
            self.queue.wake_lease_waiter();
            // A stopped processor must not hold the node's queue slot forever.
            let _ = tokio::time::timeout(std::time::Duration::from_secs(10), claimed).await;
        }
    }

    /// Where it lands through PRs, when it does.
    #[must_use]
    pub fn forge(&self) -> Option<Arc<dyn Forge>> {
        self.forge.clone()
    }

    /// Its build cache.
    #[must_use]
    pub fn cache(&self) -> PathBuf {
        self.cache.clone()
    }

    /// Queue `request`, under an id of this runner's.
    ///
    /// # Errors
    /// The queue can't be saved.
    pub async fn enqueue(&self, request: MergeRequest) -> Result<EnqueueAnswer, QueueError> {
        let enqueued = self.queue.enqueue(request).await?;
        Ok(EnqueueAnswer::from(&enqueued))
    }

    /// The queue with its newest `finished` finished entries.
    pub async fn page(&self, finished: usize) -> RunnerPage {
        let page = self.queue.page(finished).await;
        let owner = self.lease.owner().to_string();
        RunnerPage {
            entries: page.entries,
            older: page.older,
            held: page.held,
            hold: page.hold,
            paused: page.paused,
            drained: self.queue.drained(),
            recent_runs: self.queue.runs_by(PAGE_RUNS, &owner).await,
            owner,
            repository_id: self.spec.repository_id,
            claims: page.claims,
        }
    }

    /// How long its lease call under way has waited; zero with none
    /// ([`MergeQueue::renewal_waited`]).
    #[must_use]
    pub fn renewal_waited(&self) -> std::time::Duration {
        self.queue.renewal_waited()
    }

    /// [`Self::stop`] because the runner is in trouble (the machine
    /// watchdog restarting a node whose lease renewal stalled): the same
    /// stop, grace for git work under way included, but the running entry
    /// is charged one attempt, saying `why`, and fails after three as
    /// after a crash ([`MergeQueue::charge_next_stop`]).
    pub async fn stop_for_trouble(&self, why: &str) {
        self.queue.charge_next_stop(why);
        self.stop().await;
    }

    /// Stop landing: a planned stop, so the running entry, if any, goes
    /// back in its place uncharged once git work under way finished
    /// (`processor/stop.rs`). A processor that doesn't end within
    /// [`STOP_WAIT`] of the cancel is aborted, so a stop never hangs on a
    /// stuck run; its entry is then charged at the next start, as after
    /// a crash.
    pub async fn stop(&self) {
        self.cancel.cancel();
        let Some(mut task) = self.task.lock().await.take() else {
            return;
        };
        match tokio::time::timeout(STOP_WAIT, &mut task).await {
            Ok(Ok(())) => {}
            Ok(Err(error)) => {
                tracing::warn!(%error, "The merge queue runner's task ended badly");
            }
            Err(_) => {
                tracing::warn!(
                    wait_s = STOP_WAIT.as_secs(),
                    "The merge queue runner didn't stop when asked; aborting it"
                );
                task.abort();
                // Its end drops the processor's lock for the next one.
                let _ = task.await;
            }
        }
    }

    /// End this runner as a crash or a kill would: its processor is
    /// aborted without a cancel, so nothing is put back or saved, and git
    /// under way is killed (`kill_on_drop`). Returns once the processor
    /// let go of its lock, as a dead process's is freed at once. For the
    /// crash tests; a runner is stopped with [`Self::stop`].
    #[doc(hidden)]
    pub async fn abort(&self) {
        let Some(task) = self.task.lock().await.take() else {
            return;
        };
        task.abort();
        let _ = task.await;
        // The processor runs in a task of its own, aborted as this one
        // ends; it lets go of the lock once that task is dropped.
        for _ in 0..250 {
            if matches!(self.queue.processor().await, Ok(Some(_))) {
                return;
            }
            tokio::time::sleep(std::time::Duration::from_millis(20)).await;
        }
        tracing::warn!("The aborted merge queue runner still holds its processor lock");
    }

    /// Stop this runner and start a fresh one of the same spec, forge and
    /// lease times, as a new process would. The lease isn't given up: the
    /// new runner holds it as the same owner, at the same epoch, so no
    /// other queue lands in between. Its processor recovers the run this
    /// one left running, which finds a landed head on the target and is
    /// recorded merged without landing twice.
    ///
    /// # Errors
    /// The new runner couldn't open the repo, work folder or queue file
    /// within [`START_LIMIT`]; this one is stopped all the same.
    pub async fn restart(&self) -> Result<Self, QueueError> {
        self.restart_checking(self.spec.checks).await
    }

    /// [`Self::restart`], its checks run as `checks` says from now on:
    /// the hub turned the jail on or off ([`CheckConfinement`]).
    ///
    /// # Errors
    /// As [`Self::restart`].
    pub async fn restart_checking(&self, checks: CheckConfinement) -> Result<Self, QueueError> {
        self.stop().await;
        tracing::info!(repo = %self.spec.repo.display(), ?checks, "Restarting the merge queue runner");
        let spec = RunnerSpec {
            checks,
            ..self.spec.clone()
        };
        Self::start_scoped(
            spec,
            self.forge.clone(),
            self.times,
            START_LIMIT,
            self.lease.transfer_epoch(),
        )
        .await
    }

    /// Stop landing and give the lease up, for a hand-off to the hub.
    ///
    /// # Errors
    /// The lease couldn't be released on the remote (it expires on its
    /// own then).
    pub async fn release(&self) -> Result<(), QueueError> {
        self.stop().await;
        self.lease.release().await
    }
}
