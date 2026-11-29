//! The hub's side of a cloud runner (`docs/merge-queue-runner.md` §4, §6):
//! every push goes into the hub's own queue first and then to the
//! runner; each poll mirrors the runner's queue into the hub's, so the
//! Queue tab and the agents' notices read the hub's queue as always; and
//! the hub's processor may take the landing lease only once the runner
//! couldn't be reached [`FALLBACK_MISSES`] times in a row.
//!
//! ## Invariants
//!
//! - No push is lost: it is in the hub's queue file before the runner is
//!   asked, and one the runner doesn't have is sent again on every poll
//!   (queueing is idempotent on branch and head).
//! - One landing owner: the hub's lease is gated
//!   ([`RemoteLease::with_takeover_gate`]); the gate opens only while the
//!   runner is unreachable, and the lease still has to expire first. When
//!   the runner answers again, the hub hands the lease back between
//!   entries, with its queue.

use super::{RunnerApi, RunnerPage};
use crate::entry::{MergeEntry, MergeRequest, MergeStatus, QueuedPush};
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
    /// The runner missed `misses` polls; the hub waits
    Unreachable {
        /// Polls missed in a row
        misses: u32,
    },
    /// The runner is gone: the hub may take the lease once it expires,
    /// and lands while it holds it
    Fallback,
}

/// The hub's link to its runner.
pub struct RunnerLink {
    api: Arc<dyn RunnerApi>,
    local: MergeQueue,
    lease: Arc<RemoteLease>,
    gate: Arc<AtomicBool>,
    misses: AtomicU32,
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
        }
    }

    /// Queue `request`: in the hub's queue, then in the runner's. A runner
    /// that can't be reached gets it on a later poll.
    ///
    /// # Errors
    /// The hub's queue can't be saved; the push is not queued then.
    pub async fn forward(&self, request: MergeRequest) -> Result<Enqueued, QueueError> {
        let enqueued = self.local.enqueue(request.clone()).await?;
        if let Err(error) = self.api.enqueue(&request).await {
            tracing::warn!(%error, branch = %request.push.branch, "The merge queue runner didn't take a push; it is sent again");
        }
        Ok(enqueued)
    }

    /// One poll: read the runner's queue with its newest `finished`
    /// finished entries, mirror it into the hub's, send what it lacks, and
    /// say who lands. Hands the lease back when the hub holds it and the
    /// runner answers again.
    pub async fn sync(&self, finished: usize) -> LinkState {
        let page = match self.api.page(finished).await {
            Ok(page) => page,
            Err(error) => return self.missed(&error),
        };
        self.misses.store(0, Ordering::SeqCst);
        if self.lease.holds().await {
            return self.hand_back().await;
        }
        self.gate.store(false, Ordering::SeqCst);
        if let Err(error) = self.local.import(page.entries.clone()).await {
            tracing::warn!(%error, "Could not mirror the merge queue runner's queue");
        }
        self.resend(&page).await;
        LinkState::Runner
    }

    fn missed(&self, error: &super::RunnerError) -> LinkState {
        let misses = self.misses.fetch_add(1, Ordering::SeqCst) + 1;
        tracing::warn!(%error, misses, "The merge queue runner can't be reached");
        if misses < FALLBACK_MISSES {
            return LinkState::Unreachable { misses };
        }
        if !self.gate.swap(true, Ordering::SeqCst) {
            tracing::warn!("The hub may land the merge queue once the runner's lease expires");
        }
        LinkState::Fallback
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
            if let Err(error) = self.api.enqueue(&request_of(&entry)).await {
                tracing::warn!(%error, entry = %entry.id, "Could not send an entry to the merge queue runner");
                return;
            }
        }
    }

    /// The runner answers while the hub holds the lease: once no entry
    /// runs here, give the lease and the hub's queue back.
    async fn hand_back(&self) -> LinkState {
        let entries = self.local.entries().await;
        if entries
            .iter()
            .any(|entry| entry.status == MergeStatus::Running)
        {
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
