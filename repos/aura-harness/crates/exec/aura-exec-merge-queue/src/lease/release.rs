//! Releasing by hand a lease whose holder stopped renewing it
//! ([`RemoteLease::release_stale`]): the release its holder would have
//! made, made by someone else.
//!
//! ## Invariants
//!
//! - It is the compare-and-swap [`RemoteLease::release`] makes, on the
//!   sha read now, to the same owner and epoch dated expired long ago.
//!   Everything that handles a lease running out handles it: the next
//!   claim of a queue that may land takes it at `epoch + 1`.
//! - Only the lease the caller judged is released: one renewed or taken
//!   since (another record) is left as it is ([`Released::Changed`]).
//! - Two queues never land at once: a holder still alive somehow lands
//!   nothing after it, as its fenced push finds the lease moved
//!   ([`super::Fenced::NotOwner`]), and a push of its already under way
//!   wins the swap instead, so this one finds the lease changed. The
//!   remote's compare-and-swap decides, not a lock; so no `pushing` lock
//!   is taken, and the `held` lock only keeps this queue's own claims out
//!   while it reads and swaps.

use super::{LeaseRecord, RemoteLease};
use crate::error::QueueError;
use chrono::{DateTime, Utc};

/// How a release by hand went.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Released {
    /// The lease was the one expected, and is released now
    Released,
    /// The lease on the remote is no longer the one expected (renewed,
    /// taken or gone): nothing was pushed. What it is now, if any
    Changed(Option<LeaseRecord>),
}

impl RemoteLease {
    /// Release the lease on the remote when it still says `expected`,
    /// whoever holds it.
    ///
    /// # Errors
    /// The remote couldn't be read or written.
    pub async fn release_stale(&self, expected: &LeaseRecord) -> Result<Released, QueueError> {
        let mut held = self.held.lock().await;
        let Some(current) = self.read().await? else {
            return Ok(Released::Changed(None));
        };
        if &current.record != expected {
            return Ok(Released::Changed(Some(current.record)));
        }
        let record = LeaseRecord {
            expires_at: DateTime::<Utc>::UNIX_EPOCH,
            ..current.record.clone()
        };
        let sha = self.commit(&record).await?;
        if !self.swap(&current.sha, &sha).await? {
            let now = self.read().await?.map(|found| found.record);
            return Ok(Released::Changed(now));
        }
        // This queue held it (its own run that stopped renewing): it no
        // longer does, and takes it again by an ordinary claim.
        if held.as_ref().is_some_and(|mine| mine.sha == current.sha) {
            *held = None;
        }
        tracing::info!(
            holder = %current.record.owner,
            epoch = current.record.epoch,
            "Released a stale landing lease by hand"
        );
        Ok(Released::Released)
    }
}
