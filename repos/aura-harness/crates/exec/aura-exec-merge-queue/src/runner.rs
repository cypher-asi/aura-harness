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

use crate::entry::{EntryId, MergeEntry, MergeRequest};
use crate::error::QueueError;
use crate::forge::Forge;
use crate::lease::{LeaseTimes, RemoteLease};
use crate::processor::MergeQueue;
use crate::state::Enqueued;
use serde::{Deserialize, Serialize};
use std::path::PathBuf;
use std::sync::Arc;
use tokio::sync::Mutex;
use tokio::task::JoinHandle;
use tokio_util::sync::CancellationToken;

mod act;
mod intake;
mod link;
mod preship;
mod saved;
mod scan;
mod seed;
mod start;

pub use intake::{BranchIntake, IntakeReport, BRANCH_INTAKE_EVERY};
pub use link::{LinkState, Poll, PreshipAsk, RunnerLink, StopError, FALLBACK_MISSES, PRESHIP_POLL};
pub use preship::{
    PreshipJob, PreshipRequest, PreshipState, PRESHIP_LIMIT, PRESHIP_REFS, PRESHIP_SLOTS,
    SCRATCH_TTL,
};
pub use scan::RUNNER_SCAN_EVERY;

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

/// What a runner runs: the hub's `POST /v1/queue/start`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct RunnerSpec {
    /// The machine's clone of the repo
    pub repo: PathBuf,
    /// Where the queue's worktree, logs and cache live
    pub work: PathBuf,
    /// The remote the target and the lease are on (`origin`)
    pub remote: String,
    /// Who the runner holds the lease as (`runner:<machine>`)
    pub owner: String,
}

/// The queue as a runner shows it: `GET /v1/queue/page`.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct RunnerPage {
    /// The entries, oldest first
    pub entries: Vec<MergeEntry>,
    /// Finished entries older than these
    pub older: u64,
    /// Why the queue holds, when it does
    pub held: Option<String>,
    /// Who the runner holds the lease as
    pub owner: String,
    /// The hold itself, so the hub can tell the agents and report a
    /// broken target as if it had found it
    #[serde(default)]
    pub hold: Option<crate::report::Hold>,
    /// The hold made by hand, so the hub sees whether the runner follows
    /// its own ([`RunnerLink::poll`]); an older runner sends none
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub paused: Option<crate::state::Paused>,
    /// A drain holds and no step runs ([`RunnerApi::drain`]): it may be
    /// replaced now without cutting off a run
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub drained: bool,
    /// Its newest runs, newest first ([`crate::runs`]): an older runner
    /// sends none, and a record this side can't read is dropped alone
    #[serde(
        default,
        skip_serializing_if = "Vec::is_empty",
        deserialize_with = "crate::runs::lenient"
    )]
    pub recent_runs: Vec<crate::runs::RunRecord>,
}

/// A drain the hub asks of its runner: `POST /v1/queue/drain`. A zero
/// hold ends it.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct DrainRequest {
    /// How long no step starts from now, unless asked again
    pub hold_secs: u64,
}

/// A push the hub sends its runner: `POST /v1/queue/entries`. On the
/// wire it is the [`MergeRequest`] alone. The runner names the entry
/// ([`EnqueueAnswer::id`]); the `id` an older hub sends beside it is
/// ignored.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct EnqueueRequest {
    /// The push
    #[serde(flatten)]
    pub request: MergeRequest,
}

impl From<MergeRequest> for EnqueueRequest {
    fn from(request: MergeRequest) -> Self {
        Self { request }
    }
}

/// What queueing a push did: `POST /v1/queue/entries`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct EnqueueAnswer {
    /// The entry the push is in
    pub id: EntryId,
    /// `added`, `updated` or `duplicate`
    pub kind: String,
}

impl From<&Enqueued> for EnqueueAnswer {
    fn from(enqueued: &Enqueued) -> Self {
        let kind = match enqueued {
            Enqueued::Added(_) => "added",
            Enqueued::Updated(_) => "updated",
            Enqueued::Duplicate(_) => "duplicate",
        };
        Self {
            id: enqueued.id().clone(),
            kind: kind.to_string(),
        }
    }
}

/// An entry's changed files: `POST /v1/queue/files`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct FilesRecord {
    /// The entry
    pub id: EntryId,
    /// The head the files are of
    pub head: String,
    /// The files
    pub files: Vec<String>,
}

/// Entries another queue ran: `POST /v1/queue/handoff`.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Handoff {
    /// Every entry the other queue has
    pub entries: Vec<MergeEntry>,
}

/// Why a call to a runner failed: it couldn't be reached, or it refused.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
#[error("merge queue runner: {0}")]
pub struct RunnerError(pub String);

/// A runner as its client (the hub) calls it: over HTTP through the
/// node client, or in this process.
#[async_trait::async_trait]
pub trait RunnerApi: Send + Sync {
    /// Start the runner `spec` says (the one running when the same).
    async fn start(&self, spec: &RunnerSpec) -> Result<RunnerPage, RunnerError>;
    /// Queue a push; the answer names the entry, as the runner does.
    async fn enqueue(&self, request: &EnqueueRequest) -> Result<EnqueueAnswer, RunnerError>;
    /// The queue with its newest `finished` finished entries.
    async fn page(&self, finished: usize) -> Result<RunnerPage, RunnerError>;
    /// Take in the entries another queue ran; how many changed.
    async fn handoff(&self, entries: Vec<MergeEntry>) -> Result<usize, RunnerError>;
    /// Stop landing and give the lease up; the queue as it ended.
    async fn release(&self) -> Result<RunnerPage, RunnerError>;
    /// Its live feed ([`crate::live`]): what it sent so far, then each
    /// event as it happens, until the receiver is dropped or the runner
    /// goes. A runner that doesn't know the call refuses it.
    async fn live(&self) -> Result<tokio::sync::mpsc::Receiver<crate::LiveEvent>, RunnerError> {
        Err(RunnerError("this runner has no live feed".to_string()))
    }

    /// Replace the runner with a fresh one of the same spec, which keeps
    /// the lease and recovers what the old one left running; its queue.
    /// A runner that doesn't know the call refuses it.
    async fn restart(&self) -> Result<RunnerPage, RunnerError> {
        Err(RunnerError(
            "this runner can't be restarted in place".to_string(),
        ))
    }
    /// Part of a run's whole log ([`crate::live::RunLogs`]); `None` when
    /// there is no such log. A runner that doesn't know the call refuses it.
    async fn log(
        &self,
        query: &crate::live::LogQuery,
    ) -> Result<Option<crate::live::LogChunk>, RunnerError> {
        let _ = query;
        Err(RunnerError("this runner keeps no run logs".to_string()))
    }

    /// Finish the run under way and start no other for `hold`, renewed
    /// by each ask; a zero hold ends it ([`MergeQueue::drain_for`]).
    /// Whether it is drained now. A runner that doesn't know the call
    /// refuses it.
    async fn drain(&self, hold: std::time::Duration) -> Result<bool, RunnerError> {
        let _ = hold;
        Err(RunnerError("this runner can't be drained".to_string()))
    }
    /// Make a change by hand ([`crate::QueueAction`]). A runner that
    /// doesn't know the call refuses it.
    async fn act(&self, request: &ActRequest) -> Result<ActAnswer, RunnerError> {
        let _ = request;
        Err(RunnerError(
            "this runner takes no changes by hand".to_string(),
        ))
    }
    /// Start a pre-ship check of a commit an agent is about to ship
    /// ([`PreshipRequest`]); the job. A runner that doesn't know the call
    /// refuses it.
    async fn preship_start(&self, request: &PreshipRequest) -> Result<PreshipJob, RunnerError> {
        let _ = request;
        Err(RunnerError(
            "this runner runs no pre-ship checks".to_string(),
        ))
    }
    /// The pre-ship job `id`; `None` when the runner has none of that
    /// name. A runner that doesn't know the call refuses it.
    async fn preship_status(&self, id: &str) -> Result<Option<PreshipJob>, RunnerError> {
        let _ = id;
        Err(RunnerError(
            "this runner runs no pre-ship checks".to_string(),
        ))
    }
}

/// A change by hand sent to a runner.
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct ActRequest {
    /// The change
    pub action: crate::QueueAction,
    /// Who asked
    pub by: String,
    /// The branch and head of the entry it changes: an entry the hub
    /// queued while the runner was away has a provisional id there until
    /// the next mirror, so the runner finds the entry by these
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub entry: Option<(String, String)>,
}

/// What a runner made of a change by hand.
pub type ActAnswer = Result<crate::Acted, crate::Refused>;

#[async_trait::async_trait]
impl RunnerApi for QueueRunner {
    async fn start(&self, spec: &RunnerSpec) -> Result<RunnerPage, RunnerError> {
        if spec != &self.spec {
            return Err(RunnerError(format!(
                "a runner for {} runs here",
                self.spec.repo.display()
            )));
        }
        Ok(self.page(0).await)
    }

    async fn enqueue(&self, request: &EnqueueRequest) -> Result<EnqueueAnswer, RunnerError> {
        Self::enqueue(self, request.request.clone())
            .await
            .map_err(|e| RunnerError(e.to_string()))
    }

    async fn page(&self, finished: usize) -> Result<RunnerPage, RunnerError> {
        Ok(Self::page(self, finished).await)
    }

    async fn act(&self, request: &ActRequest) -> Result<ActAnswer, RunnerError> {
        self.act_for_hub(request).await
    }

    async fn drain(&self, hold: std::time::Duration) -> Result<bool, RunnerError> {
        Ok(self.queue.drain_for(hold))
    }

    async fn preship_start(&self, request: &PreshipRequest) -> Result<PreshipJob, RunnerError> {
        Ok(Self::preship_start(self, request.clone()))
    }

    async fn preship_status(&self, id: &str) -> Result<Option<PreshipJob>, RunnerError> {
        Ok(self.preship_job(id))
    }

    async fn live(&self) -> Result<tokio::sync::mpsc::Receiver<crate::LiveEvent>, RunnerError> {
        Ok(crate::live::forward(self.queue.feed()))
    }

    async fn log(
        &self,
        query: &crate::live::LogQuery,
    ) -> Result<Option<crate::live::LogChunk>, RunnerError> {
        let mut query = query.clone();
        if let Some((branch, head)) = &query.entry {
            let entries = self.queue.entries().await;
            let ours = entries
                .into_iter()
                .find(|entry| &entry.branch == branch && &entry.head == head);
            if let Some(ours) = ours {
                query.id = ours.id;
            }
        }
        Ok(self.queue.run_logs().read(&query).await)
    }

    async fn handoff(&self, entries: Vec<MergeEntry>) -> Result<usize, RunnerError> {
        self.queue
            .import(entries)
            .await
            .map_err(|e| RunnerError(e.to_string()))
    }

    async fn release(&self) -> Result<RunnerPage, RunnerError> {
        let page = Self::page(self, RELEASE_PAGE).await;
        Self::release(self)
            .await
            .map_err(|e| RunnerError(e.to_string()))?;
        Ok(page)
    }
}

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
        self.stop().await;
        tracing::info!(repo = %self.spec.repo.display(), "Restarting the merge queue runner");
        Self::start(self.spec.clone(), self.forge.clone(), self.times).await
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
