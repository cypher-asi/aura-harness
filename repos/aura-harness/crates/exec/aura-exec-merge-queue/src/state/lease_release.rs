//! The landing lease releases made by hand ([`LeaseRelease`]): who
//! released whose lease, when and why, kept in the queue file so the
//! QUEUE tab, `queue_status` and the coordinator's `queue_lease` show
//! them after a restart.
//!
//! ## Invariants
//!
//! - Only the newest [`KEPT_RELEASES`] are kept, oldest first.
//! - A release is recorded once its compare-and-swap landed on the
//!   remote; a refused one leaves no record here.

use super::QueueState;
use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};

/// How many releases the queue file keeps.
pub const KEPT_RELEASES: usize = 20;

/// A landing lease released by hand.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct LeaseRelease {
    /// Who released it
    pub by: String,
    /// Why
    pub reason: String,
    /// When
    pub at: DateTime<Utc>,
    /// Whose lease it was
    pub holder: String,
    /// Its epoch
    pub epoch: u64,
    /// When its holder last renewed it
    pub renewed_at: DateTime<Utc>,
    /// When it would have run out
    pub expires_at: DateTime<Utc>,
}

impl QueueState {
    /// Keep `release`, the newest, dropping the oldest past
    /// [`KEPT_RELEASES`].
    pub fn note_lease_release(&mut self, release: LeaseRelease) {
        self.lease_releases.push(release);
        let over = self.lease_releases.len().saturating_sub(KEPT_RELEASES);
        self.lease_releases.drain(..over);
    }
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]

    use super::*;

    fn release(n: i64) -> LeaseRelease {
        let at = DateTime::<Utc>::from_timestamp(1_800_000_000 + n * 60, 0).unwrap();
        LeaseRelease {
            by: "COO2".to_string(),
            reason: format!("cut off by a restart ({n})"),
            at,
            holder: "hub:a:b".to_string(),
            epoch: 3,
            renewed_at: at,
            expires_at: at,
        }
    }

    #[test]
    fn only_the_newest_releases_are_kept_oldest_first() {
        let mut state = QueueState::default();
        for n in 0..25 {
            state.note_lease_release(release(n));
        }
        assert_eq!(state.lease_releases.len(), KEPT_RELEASES);
        assert_eq!(state.lease_releases.first(), Some(&release(5)));
        assert_eq!(state.lease_releases.last(), Some(&release(24)));
    }

    #[test]
    fn releases_survive_a_save_and_an_older_file_has_none() {
        let mut state = QueueState::default();
        state.note_lease_release(release(1));
        let json = serde_json::to_string(&state).unwrap();
        let back: QueueState = serde_json::from_str(&json).unwrap();
        assert_eq!(back, state);

        let older = serde_json::to_string(&QueueState::default()).unwrap();
        assert!(!older.contains("lease_releases"), "{older}");
        let back: QueueState = serde_json::from_str(&older).unwrap();
        assert!(back.lease_releases.is_empty());
    }
}
