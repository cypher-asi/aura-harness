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
//! - One name per entry: the hub's. Each push the runner gets carries the
//!   hub's id, and each poll has the runner rename a waiting entry it
//!   knows by another ([`RunnerLink::match_ids`]).
//! - The runner's run shows as testing on the hub, marked `tested_by`
//!   ([`crate::QueueState::mirror`]), and is never recovered or counted
//!   as the hub's own run. One whose head the target holds, still
//!   reported running a poll later, the hub finishes as merged
//!   ([`MergeQueue::settle_landed_runs`]): a runner that landed it and
//!   stopped never holds the queue up.
//! - One hold by hand: the hub's queue file is its record. A hold or a
//!   resume is made there first, and every poll and every hand-back
//!   makes the runner's match it ([`pause`]), so neither a lease swap nor
//!   a runner on a new machine loses it, and only a resume ends it.

mod drain;
mod live;
mod pause;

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
    misses: AtomicU32,
    /// Why the last poll missed, until one answers
    last_error: std::sync::Mutex<Option<String>>,
    /// Whether missed polls open the gate ([`FALLBACK_MISSES`])
    fallback: bool,
    origins: Option<OriginFill>,
    stopped: AtomicBool,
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
            misses: AtomicU32::new(0),
            last_error: std::sync::Mutex::new(None),
            fallback: true,
            origins: None,
            stopped: AtomicBool::new(false),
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

    /// Queue `request`: in the hub's queue, then in the runner's. A runner
    /// that can't be reached gets it on a later poll.
    ///
    /// # Errors
    /// The hub's queue can't be saved; the push is not queued then.
    pub async fn forward(&self, request: MergeRequest) -> Result<Enqueued, QueueError> {
        let enqueued = self.local.enqueue(request.clone()).await?;
        if self.is_stopped() {
            return Ok(enqueued);
        }
        let named = super::EnqueueRequest {
            id: Some(enqueued.id().clone()),
            request,
        };
        if let Err(error) = self.api.enqueue(&named).await {
            tracing::warn!(%error, branch = %named.request.push.branch, "The merge queue runner didn't take a push; it is sent again");
        }
        Ok(enqueued)
    }

    /// Make a change by hand. A hold or a resume is the hub's queue's to
    /// keep: it is made there, then on the runner, and a runner that
    /// misses it follows on its next poll ([`Self::match_pause`]).
    /// A change to an entry, while the runner lands, is made there
    /// first, finding the entry by its branch and head (ids differ
    /// between the two queues); only then on the hub's queue, so the tab
    /// shows it before the next mirror. The runner's refusal is the
    /// answer, and a runner that can't be reached refuses it too: made on
    /// the hub alone it would be undone by the next mirror or hand-back.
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
            Err(error) => Ok(Err(crate::Refused(format!(
                "the merge queue runner, which lands now, can't be reached ({error}); try again"
            )))),
        }
    }

    /// One poll: read the runner's queue with its newest `finished`
    /// finished entries, mirror it into the hub's, send what it lacks, and
    /// say who lands. Hands the lease back when the hub holds it and the
    /// runner answers again.
    pub async fn sync(&self, finished: usize) -> LinkState {
        self.poll(finished).await.state
    }

    /// [`Self::sync`], also saying which entries came from the runner. The
    /// runner's finishes and holds are announced on the hub's queue
    /// ([`MergeQueue::mirror`]), so its notices and broken-target reports
    /// go on as when the hub lands.
    pub async fn poll(&self, finished: usize) -> Poll {
        if self.stopped.load(Ordering::SeqCst) {
            return Poll {
                state: LinkState::Stopped,
                added: Vec::new(),
            };
        }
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
        self.gate.store(false, Ordering::SeqCst);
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
        self.match_pause(&page).await;
        self.resend(&page).await;
        self.match_ids(&page).await;
        self.settle_landed().await;
        Poll {
            state: LinkState::Runner,
            added,
        }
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
        LinkState::Fallback
    }

    /// Stop the runner for good and take the queue back: the runner stops
    /// landing and releases the lease, the hub takes in its queue as it
    /// ended, and the hub's gate opens, so its processor takes the lease
    /// and lands from the next entry on. A runner that can't be reached
    /// is stopped all the same: its lease expires, and only then may the
    /// hub take it, so nothing lands twice. Polls end here.
    ///
    /// # Errors
    /// The runner couldn't be told (the hub takes over once its lease
    /// expires), or the hub's queue couldn't be saved.
    pub async fn stop(&self) -> Result<(), StopError> {
        self.stopped.store(true, Ordering::SeqCst);
        let released = self.api.release().await;
        let imported = match &released {
            Ok(page) => self
                .local
                .mirror(self.filled(page.entries.clone()), &page.owner, None)
                .await
                .map(|_| ()),
            Err(_) => Ok(()),
        };
        self.gate.store(true, Ordering::SeqCst);
        released.map_err(StopError::Runner)?;
        imported.map_err(StopError::Queue)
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
            let named = super::EnqueueRequest {
                request: request_of(&entry),
                id: Some(entry.id.clone()),
            };
            if let Err(error) = self.api.enqueue(&named).await {
                tracing::warn!(%error, entry = %entry.id, "Could not send an entry to the merge queue runner");
                return;
            }
        }
    }

    /// Have the runner name its waiting entries as the hub does: send it
    /// the hub's record of each one it knows under another id, which it
    /// takes in under the hub's id ([`crate::QueueState::import`]).
    /// Entries queued before the hub named them, or whose name was taken
    /// there, agree within a poll or two.
    async fn match_ids(&self, page: &RunnerPage) {
        let ours = self.local.entries().await;
        let misnamed: Vec<MergeEntry> = ours
            .into_iter()
            .filter(|entry| entry.status == MergeStatus::Queued)
            .filter(|entry| {
                page.entries.iter().any(|theirs| {
                    theirs.status == MergeStatus::Queued
                        && theirs.branch == entry.branch
                        && theirs.head == entry.head
                        && theirs.id != entry.id
                })
            })
            .collect();
        if misnamed.is_empty() {
            return;
        }
        if let Err(error) = self.api.handoff(misnamed).await {
            tracing::warn!(%error, "Could not give the runner the hub's entry ids; tried again next poll");
        }
    }

    /// The runner answers while the hub holds the lease: once no entry
    /// runs here, give the lease and the hub's queue back, the hub's hold
    /// by hand first, so the runner never lands a run the hub held. A
    /// runner whose hold couldn't be made to match doesn't get the lease
    /// yet; the next poll tries again.
    async fn hand_back(&self, page: &RunnerPage) -> LinkState {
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
        self.gate.store(false, Ordering::SeqCst);
        if let Err(error) = self.lease.release().await {
            tracing::warn!(%error, "Could not release the landing lease; it expires on its own");
        }
        match self.api.handoff(entries).await {
            Ok(changed) => {
                tracing::info!(changed, "Handed the merge queue back to its runner");
            }
            Err(error) => {
                tracing::warn!(%error, "The runner didn't take the hub's queue; it is sent again");
            }
        }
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
