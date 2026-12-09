//! The hub's side of a cloud runner (`docs/merge-queue-runner.md` §4, §6):
//! every push goes into the hub's own queue first and then to the
//! runner; each poll mirrors the runner's queue into the hub's, so the
//! Queue tab and the agents' notices read the hub's queue as always; and
//! the hub's processor may take the landing lease only once the runner
//! couldn't be reached [`FALLBACK_MISSES`] times in a row, or never, on a
//! link [`RunnerLink::without_fallback`], until the runner is stopped.
//!
//! ## Invariants
//!
//! - No push is lost: it is in the hub's queue file before the runner is
//!   asked, and one the runner doesn't have is sent again on every poll
//!   (queueing is idempotent on branch and head).
//! - One landing owner: the hub's lease is gated
//!   ([`RemoteLease::with_takeover_gate`]); the gate opens only while the
//!   runner is unreachable (with a fallback) or stopped, and the lease
//!   still has to expire first. When the runner answers again, the hub
//!   hands the lease back between entries, with its queue.
//! - One name per entry: the runner's (`docs/merge-queue-roadmap.md`
//!   §2.2). A push the hub sends takes the id the runner answers with
//!   ([`RunnerLink::forward`]); one queued while the runner was away
//!   waits under a provisional hub id, and every mirror gives each entry
//!   the runner's ([`crate::QueueState::mirror`]).
//! - The runner's run shows as testing on the hub, marked `tested_by`
//!   ([`crate::QueueState::mirror`]), and is never recovered or counted
//!   as the hub's own run. One whose head the target holds, still
//!   reported running a poll later, the hub finishes as merged
//!   ([`MergeQueue::settle_landed_runs`]): a runner that landed it and
//!   stopped never holds the queue up.
//! - A machine the hub recycles is mirrored once more first
//!   ([`RunnerLink::mirror_last`]), so the end of a run since the last
//!   poll reaches the hub before the machine goes down.
//! - One hold by hand: the hub's queue file is its record. A hold or a
//!   resume is made there first, and every poll and every hand-back
//!   makes the runner's match it ([`pause`]), so neither a lease swap nor
//!   a runner on a new machine loses it, and only a resume ends it.
//! - No change by hand to an entry is lost to a runner that can't be
//!   reached: it is made on the hub's queue and kept in its file, and
//!   sent to the runner on the next poll it answers, before that poll's
//!   mirror ([`unsent`]).

mod drain;
mod live;
mod pause;
mod preship;
mod stop;
mod unsent;

pub use drain::LastMirror;
pub use preship::{PreshipAsk, PRESHIP_POLL};

use super::{RunnerApi, RunnerPage};
use crate::entry::{MergeEntry, MergeRequest, MergeStatus, Origin, QueuedPush};
use crate::error::QueueError;
use crate::lease::RemoteLease;
use crate::processor::MergeQueue;
use crate::state::Enqueued;
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};
use std::sync::Arc;

/// Polls in a row the runner must miss before the hub may take over.
pub const FALLBACK_MISSES: u32 = 3;

/// Who lands, as the last poll found it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LinkState {
    /// The runner answers and lands
    Runner,
    /// The runner missed `misses` polls; the hub waits (for good, on a
    /// link without a fallback)
    Unreachable {
        /// Polls missed in a row
        misses: u32,
    },
    /// The runner is gone: the hub may take the lease once it expires,
    /// and lands while it holds it
    Fallback,
    /// The user stopped the runner ([`RunnerLink::stop`]): the hub lands
    Stopped,
}

/// What one poll found ([`RunnerLink::poll`]).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Poll {
    /// Who lands now
    pub state: LinkState,
    /// Entries the runner had that the hub's queue lacked (PRs its scan
    /// found), now in the hub's queue
    pub added: Vec<crate::entry::EntryId>,
}

/// Fills in an entry's origin the runner couldn't: the agent behind an
/// agent code.
pub type OriginFill = Arc<dyn Fn(&Origin) -> Option<Origin> + Send + Sync>;

/// The hub's link to its runner.
pub struct RunnerLink {
    api: Arc<dyn RunnerApi>,
    local: MergeQueue,
    lease: Arc<RemoteLease>,
    gate: Arc<AtomicBool>,
    gate_change: std::sync::Mutex<()>,
    misses: AtomicU32,
    /// Why the last poll missed, until one answers
    last_error: std::sync::Mutex<Option<String>>,
    /// Whether missed polls open the gate ([`FALLBACK_MISSES`])
    fallback: bool,
    origins: Option<OriginFill>,
    stopped: AtomicBool,
    stop: tokio_util::sync::CancellationToken,
    /// Woken when the runner's live feed says a step began or a run ended
    poll_now: tokio::sync::Notify,
}

impl RunnerLink {
    /// A link to `api` for the hub's queue `local`, whose processor lands
    /// with `lease`, gated by `gate`; the gate starts shut.
    #[must_use]
    pub fn new(
        api: Arc<dyn RunnerApi>,
        local: MergeQueue,
        lease: Arc<RemoteLease>,
        gate: Arc<AtomicBool>,
    ) -> Self {
        gate.store(false, Ordering::SeqCst);
        Self {
            api,
            local,
            lease,
            gate,
            gate_change: std::sync::Mutex::new(()),
            misses: AtomicU32::new(0),
            last_error: std::sync::Mutex::new(None),
            fallback: true,
            origins: None,
            stopped: AtomicBool::new(false),
            stop: tokio_util::sync::CancellationToken::new(),
            poll_now: tokio::sync::Notify::new(),
        }
    }

    /// This link, never opening the gate for a runner that can't be
    /// reached: merges wait for it, and only [`Self::stop`] gives the
    /// queue to the hub.
    #[must_use]
    pub fn without_fallback(mut self) -> Self {
        self.fallback = false;
        self
    }

    /// This link, filling in with `fill` the origin of each entry the
    /// runner names no agent for (one its PR scan queued).
    #[must_use]
    pub fn with_origins(mut self, fill: OriginFill) -> Self {
        self.origins = Some(fill);
        self
    }

    /// The hub's lease: held while the hub lands.
    #[must_use]
    pub fn lease(&self) -> &Arc<RemoteLease> {
        &self.lease
    }

    /// Queue `request`: in the hub's queue, then in the runner's, and
    /// under the runner's id for it on both. A runner that can't be
    /// reached gets it on a later poll (and finds it on the remote
    /// itself, [`super::BranchIntake`]); it waits under a provisional id
    /// of the hub's until the next mirror names it.
    ///
    /// # Errors
    /// The hub's queue can't be saved; the push is not queued then.
    pub async fn forward(&self, request: MergeRequest) -> Result<Enqueued, QueueError> {
        let enqueued = self.local.enqueue(request.clone()).await?;
        if self.is_stopped() {
            return Ok(enqueued);
        }
        let (branch, head) = (request.push.branch.clone(), request.push.head.clone());
        let answer = match self.api.enqueue(&request.into()).await {
            Ok(answer) => answer,
            Err(error) => {
                tracing::warn!(%error, %branch, "The merge queue runner didn't take a push; it is sent again");
                return Ok(enqueued);
            }
        };
        let named = self.local.take_name(&branch, &head, &answer.id).await?;
        Ok(match named {
            crate::Naming::Same | crate::Naming::Taken => renamed(&enqueued, answer.id),
            crate::Naming::Fixed | crate::Naming::Clash => enqueued,
        })
    }

    /// Make a change by hand. A hold or a resume is the hub's queue's to
    /// keep: it is made there, then on the runner, and a runner that
    /// misses it follows on its next poll ([`Self::match_pause`]).
    /// A change to an entry, while the runner lands, is made there
    /// first, finding the entry by its branch and head (ids differ
    /// between the two queues); only then on the hub's queue, so the tab
    /// shows it before the next mirror. The runner's refusal is the
    /// answer. A runner that can't be reached gets it later: it is made
    /// on the hub's queue and kept there, and the next poll the runner
    /// answers sends it before it mirrors ([`Self::act_unreached`]).
    /// While the hub lands (the link stopped, or the hub holding the
    /// lease) it is made on the hub's queue alone. A clear of the history
    /// is always the hub's alone: the QUEUE tab shows the hub's history,
    /// and the mirror leaves out what finished before it
    /// ([`crate::QueueState::cleared_away`]).
    ///
    /// # Errors
    /// The hub's queue can't be saved.
    pub async fn act(
        &self,
        action: crate::QueueAction,
        by: &str,
    ) -> Result<crate::runner::ActAnswer, QueueError> {
        if action == crate::QueueAction::ClearHistory
            || self.is_stopped()
            || self.lease.holds().await
        {
            return self.local.act(action, by).await;
        }
        let entry = match action.id() {
            Some(id) => {
                let entries = self.local.entries().await;
                match entries.into_iter().find(|entry| &entry.id == id) {
                    Some(entry) => Some((entry.branch, entry.head)),
                    None => return Ok(Err(crate::Refused(format!("no entry {id} in the queue")))),
                }
            }
            None => return self.act_on_hold(action, by).await,
        };
        let request = crate::runner::ActRequest {
            action: action.clone(),
            by: by.to_string(),
            entry,
        };
        match self.api.act(&request).await {
            Ok(Ok(acted)) => {
                if let Ok(Err(refused)) = self.local.act(action, by).await {
                    tracing::info!(%refused, "The hub's queue differs from the runner's; the next mirror evens it");
                }
                Ok(Ok(acted))
            }
            Ok(Err(refused)) => Ok(Err(refused)),
            Err(error) => self.act_unreached(action, by, &error).await,
        }
    }

    /// One poll: read the runner's queue with its newest `finished`
    /// finished entries, send it the changes by hand kept for it, mirror
    /// it into the hub's, send what it lacks, and say who lands. Hands
    /// the lease back when the hub holds it and the runner answers again.
    pub async fn sync(&self, finished: usize) -> LinkState {
        self.poll(finished).await.state
    }

    /// [`Self::sync`], also saying which entries came from the runner. The
    /// runner's finishes and holds are announced on the hub's queue
    /// ([`MergeQueue::mirror`]), so its notices and broken-target reports
    /// go on as when the hub lands.
    pub async fn poll(&self, finished: usize) -> Poll {
        tokio::select! {
            biased;
            () = self.stop.cancelled() => Poll { state: LinkState::Stopped, added: Vec::new() },
            poll = self.poll_running(finished) => poll,
        }
    }

    async fn poll_running(&self, finished: usize) -> Poll {
        let page = match self.api.page(finished).await {
            Ok(page) => page,
            Err(error) => {
                let state = self.missed(&error);
                self.settle_landed().await;
                return Poll {
                    state,
                    added: Vec::new(),
                };
            }
        };
        self.misses.store(0, Ordering::SeqCst);
        *self.error_slot() = None;
        if self.lease.holds().await {
            return Poll {
                state: self.hand_back(&page).await,
                added: Vec::new(),
            };
        }
        if !self.close_gate() {
            return Poll {
                state: LinkState::Stopped,
                added: Vec::new(),
            };
        }
        let page = self.after_unsent(page, finished).await;
        let added = self.mirror_page(&page).await;
        self.match_pause(&page).await;
        self.resend(&page).await;
        self.settle_landed().await;
        Poll {
            state: LinkState::Runner,
            added,
        }
    }

    /// Mirror `page`, the runner's queue, with its runs and its claims,
    /// into the hub's; returns the entries the hub lacked.
    async fn mirror_page(&self, page: &RunnerPage) -> Vec<crate::entry::EntryId> {
        let entries = self.filled(page.entries.clone());
        let added = match self
            .local
            .mirror(entries, &page.owner, page.hold.clone())
            .await
        {
            Ok(added) => added,
            Err(error) => {
                tracing::warn!(%error, "Could not mirror the merge queue runner's queue");
                Vec::new()
            }
        };
        if let Err(error) = self.local.mirror_runs(&page.recent_runs, &page.owner).await {
            tracing::warn!(%error, "Could not mirror the merge queue runner's runs");
        }
        self.local.mirror_claims(page.claims.clone());
        added
    }

    /// Finish each run the hub only mirrors that landed without the
    /// runner saying so ([`MergeQueue::settle_landed_runs`], which logs
    /// each one).
    async fn settle_landed(&self) {
        if let Err(error) = self.local.settle_landed_runs().await {
            tracing::warn!(%error, "Could not settle the runner's landed runs; tried again next poll");
        }
    }

    fn filled(&self, mut entries: Vec<MergeEntry>) -> Vec<MergeEntry> {
        let Some(fill) = &self.origins else {
            return entries;
        };
        for entry in entries
            .iter_mut()
            .filter(|entry| entry.origin.agent.is_none())
        {
            if let Some(origin) = fill(&entry.origin) {
                entry.origin = origin;
            }
        }
        entries
    }

    fn missed(&self, error: &super::RunnerError) -> LinkState {
        let misses = self.misses.fetch_add(1, Ordering::SeqCst) + 1;
        tracing::warn!(%error, misses, "The merge queue runner can't be reached");
        *self.error_slot() = Some(error.to_string());
        if misses < FALLBACK_MISSES || !self.fallback {
            return LinkState::Unreachable { misses };
        }
        if !self.gate.swap(true, Ordering::SeqCst) {
            tracing::warn!("The hub may land the merge queue once the runner's lease expires");
        }
        self.local.own_claims();
        LinkState::Fallback
    }

    /// Why the last poll couldn't reach the runner; `None` once one did.
    #[must_use]
    pub fn last_error(&self) -> Option<String> {
        self.error_slot().clone()
    }

    fn error_slot(&self) -> std::sync::MutexGuard<'_, Option<String>> {
        self.last_error
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
    }

    /// Whether the runner was stopped.
    #[must_use]
    pub fn is_stopped(&self) -> bool {
        self.stopped.load(Ordering::SeqCst)
    }

    /// Have the runner replace itself with a fresh one on its node
    /// ([`RunnerApi::restart`]): a processor stuck in a run is stopped,
    /// and the new one recovers it. The next poll mirrors what it found.
    ///
    /// # Errors
    /// The link was stopped, or the runner can't be reached or can't
    /// restart in place (a node from before the call).
    pub async fn restart(&self) -> Result<(), super::RunnerError> {
        if self.is_stopped() {
            return Err(super::RunnerError("the runner was stopped".to_string()));
        }
        self.api.restart().await.map(|_| ())
    }

    /// Part of a run's whole log, as the runner kept it.
    ///
    /// # Errors
    /// The runner can't be reached or keeps no logs.
    pub async fn log(
        &self,
        query: &crate::live::LogQuery,
    ) -> Result<Option<crate::live::LogChunk>, super::RunnerError> {
        self.api.log(query).await
    }

    /// Send the runner every waiting entry of the hub's it lacks.
    async fn resend(&self, page: &RunnerPage) {
        let known = |entry: &MergeEntry| {
            page.entries
                .iter()
                .any(|theirs| theirs.branch == entry.branch && theirs.head == entry.head)
        };
        for entry in self.local.entries().await {
            if entry.status != MergeStatus::Queued || known(&entry) {
                continue;
            }
            if let Err(error) = self.api.enqueue(&request_of(&entry).into()).await {
                tracing::warn!(%error, entry = %entry.id, "Could not send an entry to the merge queue runner");
                return;
            }
        }
    }

    /// The runner answers while the hub holds the lease: once no entry
    /// runs here, give the lease and the hub's queue back, the hub's hold
    /// by hand first, so the runner never lands a run the hub held. A
    /// runner whose hold couldn't be made to match doesn't get the lease
    /// yet; the next poll tries again.
    async fn hand_back(&self, page: &RunnerPage) -> LinkState {
        // The hub lands until the hand-back is done: its loop's note is the one.
        self.local.own_claims();
        let entries = self.local.entries().await;
        // A run the hub only mirrored is the runner's, not one of its own.
        if entries
            .iter()
            .any(|entry| entry.status == MergeStatus::Running && entry.tested_by.is_none())
        {
            return LinkState::Fallback;
        }
        if !self.match_pause(page).await {
            return LinkState::Fallback;
        }
        if let Err(error) = self.api.handoff(entries).await {
            tracing::warn!(%error, "The runner didn't take the hub's queue; retaining the lease");
            return LinkState::Fallback;
        }
        if let Err(error) = self.local.forget_unsent().await {
            tracing::warn!(%error, "Could not forget the changes the hub's queue carried to the runner");
        }
        if !self.close_gate() {
            return LinkState::Stopped;
        }
        if let Err(error) = self.lease.release().await {
            tracing::warn!(%error, "Could not release the landing lease");
            return LinkState::Fallback;
        }
        self.local.mirror_claims(page.claims.clone());
        LinkState::Runner
    }
}

/// Why [`RunnerLink::stop`] couldn't do all of it. The runner is stopped
/// and the hub lands either way.
#[derive(Debug, thiserror::Error)]
pub enum StopError {
    /// The runner couldn't be told; its lease expires on its own
    #[error("the runner couldn't be told to stop ({0}); the hub lands once its lease expires")]
    Runner(super::RunnerError),
    /// The runner's queue couldn't be taken in
    #[error("the runner's queue couldn't be taken in: {0}")]
    Queue(QueueError),
}

/// `enqueued`, under the runner's id `id`.
fn renamed(enqueued: &Enqueued, id: crate::EntryId) -> Enqueued {
    match enqueued {
        Enqueued::Added(_) => Enqueued::Added(id),
        Enqueued::Updated(_) => Enqueued::Updated(id),
        Enqueued::Duplicate(_) => Enqueued::Duplicate(id),
    }
}

/// The push `entry` lands.
fn request_of(entry: &MergeEntry) -> MergeRequest {
    MergeRequest {
        push: QueuedPush {
            branch: entry.branch.clone(),
            head: entry.head.clone(),
            remote: entry.remote.clone(),
        },
        origin: entry.origin.clone(),
    }
}
