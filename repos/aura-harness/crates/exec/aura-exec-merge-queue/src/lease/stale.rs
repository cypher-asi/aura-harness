//! A lease an earlier run of this queue left behind: a hub restarted
//! while it landed (its runner stopped) comes back with its runner on and
//! its takeover gate shut. It may not renew the lease its earlier run
//! still holds on the remote, and its runner may not take a live lease of
//! another owner, so without a hand-back nobody lands until that lease
//! expires, plus the skew: twelve minutes.
//!
//! ## Invariants
//!
//! - Only a queue that doesn't hold its own owner's live lease in this
//!   process lets go of it. Owners are one per queue (a hub's is a tag of
//!   its repo's place), and only a processor, holding the queue's
//!   processor lock, claims; so that lease was left by a run that is
//!   gone.
//! - Letting go is the compare-and-swap [`RemoteLease::release`] makes,
//!   dated expired: a run still alive somehow can't land on it, as its
//!   fenced push finds the lease moved ([`super::Fenced::NotOwner`]).
//! - A lease already released or expired past the skew is left as it is,
//!   so polls don't push it again and again.

use super::{Held, LeaseRecord, RemoteLease};
use chrono::{DateTime, Utc};

impl RemoteLease {
    /// Give up `current`, the lease on the remote, when it is this
    /// queue's own and still live though this queue doesn't hold it: an
    /// earlier run's, which would keep the runner waiting. Failures are
    /// logged; the lease then expires on its own.
    pub(super) async fn let_go_of_earlier_run(&self, current: Option<&Held>, now: DateTime<Utc>) {
        let Some(found) = current.filter(|found| {
            found.record.owner == self.owner && now < found.record.expires_at + self.times.skew
        }) else {
            return;
        };
        let record = LeaseRecord {
            expires_at: DateTime::<Utc>::UNIX_EPOCH,
            ..found.record.clone()
        };
        let swapped = match self.commit(&record).await {
            Ok(sha) => self.swap(&found.sha, &sha).await,
            Err(error) => Err(error),
        };
        match swapped {
            Ok(true) => tracing::info!(
                owner = %self.owner,
                epoch = record.epoch,
                "Let go of the landing lease an earlier run of this queue held; its runner lands"
            ),
            Ok(false) => {}
            Err(error) => tracing::warn!(
                %error,
                "Could not let go of an earlier run's landing lease; it expires on its own"
            ),
        }
    }
}
