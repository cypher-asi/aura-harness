//! What the last read of the lease found, kept for whoever watches the
//! queue: a hub whose runner lands can't see the runner's processor, but
//! it can see whether the runner still renews its lease. A runner that
//! lands, or waits for work, renews it every poll; one stuck in a run
//! (q844 on 2026-12-04, hung in its landing push) stops renewing it.
//!
//! ## Invariants
//!
//! - Every successful read of the remote's lease is kept, with the time
//!   of the read by the lease's clock; a failed read keeps the last one.
//! - A lease looks dead only from a read at most [`SEEN_FRESH`] old: a
//!   stale read says nothing, so nothing acts on it.
//! - Dead means nobody may be landing on it: no lease at all, or one
//!   expired more than the skew ago (a released one included), the same
//!   rule by which another queue may take it over.

use super::{LeaseRecord, RemoteLease};
use chrono::{DateTime, Duration, Utc};

/// Longest ago a read of the lease may have been for it to count.
pub const SEEN_FRESH: Duration = Duration::minutes(2);

/// The lease on the remote, as a read found it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SeenLease {
    /// The lease found; `None` when the remote had none
    pub record: Option<LeaseRecord>,
    /// When it was read, by the lease's clock
    pub at: DateTime<Utc>,
}

impl SeenLease {
    /// Whether, at `now`, this read says nobody holds a live lease: the
    /// read is fresh ([`SEEN_FRESH`]) and found no lease, or one expired
    /// more than `skew` before the read.
    #[must_use]
    pub fn is_dead(&self, now: DateTime<Utc>, skew: Duration) -> bool {
        if now - self.at > SEEN_FRESH {
            return false;
        }
        self.record
            .as_ref()
            .is_none_or(|record| record.expires_at + skew <= self.at)
    }
}

impl RemoteLease {
    /// What the last read of the remote's lease found, if any read
    /// worked yet.
    #[must_use]
    pub fn seen(&self) -> Option<SeenLease> {
        self.seen
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .clone()
    }

    /// Whether the last read says nobody lands on the lease now
    /// ([`SeenLease::is_dead`], by this lease's clock and skew); `false`
    /// with no read yet.
    #[must_use]
    pub fn looks_dead(&self) -> bool {
        self.seen()
            .is_some_and(|seen| seen.is_dead((self.clock)(), self.times.skew))
    }

    /// Keep `record`, just read.
    pub(super) fn keep_seen(&self, record: Option<&LeaseRecord>) {
        let seen = SeenLease {
            record: record.cloned(),
            at: (self.clock)(),
        };
        *self
            .seen
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner) = Some(seen);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const SKEW: Duration = Duration::minutes(2);

    fn seen(expires_in_minutes: i64, read_at: DateTime<Utc>) -> SeenLease {
        SeenLease {
            record: Some(LeaseRecord {
                owner: "runner:r".to_string(),
                epoch: 1,
                expires_at: read_at + Duration::minutes(expires_in_minutes),
            }),
            at: read_at,
        }
    }

    #[test]
    fn a_live_lease_or_one_within_the_skew_is_not_dead() {
        let now = Utc::now();
        assert!(!seen(5, now).is_dead(now, SKEW));
        assert!(!seen(-1, now).is_dead(now, SKEW), "within the skew");
    }

    #[test]
    fn a_lease_expired_past_the_skew_or_none_at_all_is_dead() {
        let now = Utc::now();
        assert!(seen(-3, now).is_dead(now, SKEW));
        let none = SeenLease {
            record: None,
            at: now,
        };
        assert!(none.is_dead(now, SKEW));
    }

    #[test]
    fn a_stale_read_says_nothing() {
        let read = Utc::now() - Duration::minutes(3);
        assert!(!seen(-30, read).is_dead(Utc::now(), SKEW));
    }
}
