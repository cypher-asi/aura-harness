//! Reading the lease without taking it: how a hub tells a runner that
//! lands from one that stopped (`docs/merge-queue-runner.md` §6). The
//! lease is the one fact about the runner that doesn't depend on the
//! runner answering: its owner renews it every 30 seconds while its
//! processor runs, and it runs out when that stops.

use super::{LeaseRecord, LeaseTimes, RemoteLease};
use crate::error::QueueError;
use chrono::{DateTime, Utc};

/// What the lease on the remote says of who lands, at a time.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum LeaseSeen {
    /// No lease was ever written
    None,
    /// `owner` holds it until `until`
    Live {
        /// Its owner
        owner: String,
        /// When it runs out unless renewed
        until: DateTime<Utc>,
    },
    /// `owner` stopped renewing it: it ran out at `at`, and the skew
    /// margin has passed too, so another queue may take it
    Expired {
        /// Its last owner
        owner: String,
        /// When it ran out
        at: DateTime<Utc>,
    },
}

impl LeaseSeen {
    /// What `record` says at `now`, with `times`' skew margin.
    #[must_use]
    pub fn of(record: Option<&LeaseRecord>, times: LeaseTimes, now: DateTime<Utc>) -> Self {
        match record {
            None => Self::None,
            Some(record) if now < record.expires_at + times.skew => Self::Live {
                owner: record.owner.clone(),
                until: record.expires_at,
            },
            Some(record) => Self::Expired {
                owner: record.owner.clone(),
                at: record.expires_at,
            },
        }
    }
}

impl RemoteLease {
    /// The lease on the remote now, read and left as it is.
    ///
    /// # Errors
    /// The remote couldn't be read.
    pub async fn peek(&self) -> Result<Option<LeaseRecord>, QueueError> {
        Ok(self.read().await?.map(|held| held.record))
    }

    /// [`Self::peek`], as what it says of who lands now.
    ///
    /// # Errors
    /// The remote couldn't be read.
    pub async fn seen(&self) -> Result<LeaseSeen, QueueError> {
        let record = self.peek().await?;
        Ok(LeaseSeen::of(record.as_ref(), self.times, (self.clock)()))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use chrono::Duration;

    fn record(expires_at: DateTime<Utc>) -> LeaseRecord {
        LeaseRecord {
            owner: "runner:aura-queue-1".to_string(),
            epoch: 3,
            expires_at,
        }
    }

    #[test]
    fn a_lease_is_live_until_its_skew_margin_has_passed_too() {
        let times = LeaseTimes::default();
        let now = Utc::now();
        assert_eq!(LeaseSeen::of(None, times, now), LeaseSeen::None);
        let ran_out = now - Duration::minutes(1);
        assert!(matches!(
            LeaseSeen::of(Some(&record(ran_out)), times, now),
            LeaseSeen::Live { .. }
        ));
        let long_ago = now - Duration::minutes(3);
        assert_eq!(
            LeaseSeen::of(Some(&record(long_ago)), times, now),
            LeaseSeen::Expired {
                owner: "runner:aura-queue-1".to_string(),
                at: long_ago,
            }
        );
    }
}
