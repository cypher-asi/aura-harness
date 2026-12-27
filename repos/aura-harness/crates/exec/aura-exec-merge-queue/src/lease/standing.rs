//! Whether the lease's holder is alive, read from the lease alone, and
//! whether a person may release it ([`release_verdict`]): the same for
//! every holder, a hub, a cloud runner or a lease no record names.
//!
//! ## Invariants
//!
//! - A holder renews its lease every [`crate::processor`] poll while it
//!   waits (15 s) and every 30 s during a run, each renewal dated
//!   [`LeaseTimes::ttl`] ahead. With matching versions it was last
//!   renewed at `expires_at - ttl`. Older long grants look fresher.
//!   With defaults, automatic expiry wins at
//!   [`STALE_AFTER`]: a few renewals missed, plus the skew
//!   margin for clocks that disagree.
//! - Only a stale lease is released by hand. A live one, idle or testing,
//!   is never: it lands or lets go on its own, and a live holder would
//!   take it back on its next renewal anyway. An expired one needs no
//!   release: the next claim of a queue that may land takes it.

use super::{LeaseRecord, LeaseTimes, RemoteLease};
use crate::entry::EntryId;
use crate::state::Refused;
use chrono::{DateTime, Duration, Utc};

/// How long a holder may go without renewing before it counts as gone.
pub const STALE_AFTER: Duration = Duration::minutes(4);

/// How a lease's holder stands, at a time.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Standing {
    /// Renewed within [`STALE_AFTER`]: its holder is alive
    Live,
    /// Not renewed for [`STALE_AFTER`] or more, though not yet free to
    /// take: its holder stopped
    Stale,
    /// Past its expiry and the skew: any queue that may land takes it
    Expired,
}

impl Standing {
    /// Its name, as the coordinator's tools say it.
    #[must_use]
    pub const fn label(self) -> &'static str {
        match self {
            Self::Live => "live",
            Self::Stale => "stale",
            Self::Expired => "expired",
        }
    }
}

/// A lease record read at a time: when it was renewed, when it is free
/// to take, and how its holder stands.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LeaseState {
    /// The record on the remote
    pub record: LeaseRecord,
    /// Policy estimate using the reader TTL; not an observed timestamp.
    pub renewed_at: DateTime<Utc>,
    /// From when another queue may take it, unless renewed
    pub free_from: DateTime<Utc>,
    /// How its holder stands
    pub standing: Standing,
}

impl LeaseState {
    /// What `record` says at `now`, with `times`.
    #[must_use]
    pub fn of(record: &LeaseRecord, times: LeaseTimes, now: DateTime<Utc>) -> Self {
        let renewed_at = record.expires_at - times.ttl;
        let free_from = record.expires_at + times.skew;
        let standing = if now >= free_from {
            Standing::Expired
        } else if now - renewed_at >= STALE_AFTER {
            Standing::Stale
        } else {
            Standing::Live
        };
        Self {
            record: record.clone(),
            renewed_at,
            free_from,
            standing,
        }
    }

    /// A displayable estimate. A legacy grant or clock skew can put the
    /// policy estimate in the future. Never present that as a heartbeat.
    #[must_use]
    pub fn estimated_renewal(&self, now: DateTime<Utc>) -> Option<DateTime<Utc>> {
        (self.renewed_at <= now && self.record.expires_at != DateTime::<Utc>::UNIX_EPOCH)
            .then_some(self.renewed_at)
    }

    /// How long ago, at `now`, it was renewed; never negative.
    #[must_use]
    pub fn since_renewal(&self, now: DateTime<Utc>) -> Duration {
        (now - self.renewed_at).max(Duration::zero())
    }
}

/// Whether the lease `state` (none on the remote: `None`) may be released
/// by hand at `now`, with `testing` under test in this queue: the stale
/// lease, or why not.
///
/// # Errors
/// [`Refused`], saying why: no lease, a live holder (naming the entries
/// under test), or a lease already free to take.
pub fn release_verdict<'a>(
    state: Option<&'a LeaseState>,
    testing: &[EntryId],
    now: DateTime<Utc>,
) -> Result<&'a LeaseState, Refused> {
    let Some(state) = state else {
        return Err(Refused(
            "there is no landing lease on the remote to release".to_string(),
        ));
    };
    let holder = &state.record.owner;
    match state.standing {
        Standing::Stale => Ok(state),
        Standing::Expired => Err(Refused(format!(
            "the lease of {holder} ran out at {} UTC and is free to take since {} UTC; \
             the next claim takes it, so there is nothing to release",
            hhmm(state.record.expires_at),
            hhmm(state.free_from)
        ))),
        Standing::Live => {
            let under_test = if testing.is_empty() {
                String::new()
            } else {
                let ids: Vec<&str> = testing.iter().map(EntryId::as_str).collect();
                format!(" and {} is under test", ids.join(", "))
            };
            if state.estimated_renewal(now).is_none() {
                return Err(Refused(format!(
                    "{holder} has a live lease{under_test}; renewal time unknown (different grant length or clock skew). A live lease cannot be released"
                )));
            }
            Err(Refused(format!(
                "{holder} is alive: it renewed the lease {}s ago{under_test}. A live holder is \
                 never released; it lands or lets go on its own. It counts as stale once it \
                 hasn't renewed for {} min, from {} UTC",
                state.since_renewal(now).num_seconds(),
                STALE_AFTER.num_minutes(),
                hhmm(state.renewed_at + STALE_AFTER)
            )))
        }
    }
}

/// `at` as `HH:MM`.
fn hhmm(at: DateTime<Utc>) -> String {
    at.format("%H:%M").to_string()
}

impl RemoteLease {
    /// How long its leases last, and the skew margin.
    #[must_use]
    pub const fn times(&self) -> LeaseTimes {
        self.times
    }

    /// The time by the clock it dates leases by.
    #[must_use]
    pub fn now(&self) -> DateTime<Utc> {
        (self.clock)()
    }
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]

    use super::*;

    fn at(minute: i64) -> DateTime<Utc> {
        DateTime::<Utc>::from_timestamp(1_800_000_000, 0).unwrap_or_default()
            + Duration::minutes(minute)
    }

    /// A lease renewed at minute `renewed`, read at minute `now`.
    fn read(renewed: i64, now: i64) -> LeaseState {
        // Long grants still have a manual release window.
        let times = LeaseTimes {
            ttl: Duration::minutes(10),
            ..LeaseTimes::default()
        };
        let record = LeaseRecord {
            owner: "hub:a:b".to_string(),
            epoch: 4,
            expires_at: at(renewed) + times.ttl,
        };
        LeaseState::of(&record, times, at(now))
    }

    #[test]
    fn a_holder_stands_by_how_long_ago_it_renewed() {
        let cases = [
            (0, 0, Standing::Live),
            (0, 3, Standing::Live),
            (0, 4, Standing::Stale),
            (0, 11, Standing::Stale),
            (0, 12, Standing::Expired),
            (0, 60, Standing::Expired),
        ];
        for (renewed, now, standing) in cases {
            assert_eq!(read(renewed, now).standing, standing, "at {now}");
        }
        let state = read(0, 5);
        assert_eq!(
            (state.renewed_at, state.free_from),
            (at(0), at(12)),
            "renewed at its expiry less the ttl, free after the skew"
        );
        assert_eq!(state.since_renewal(at(5)), Duration::minutes(5));
    }

    #[test]
    fn a_released_lease_reads_as_expired() {
        let record = LeaseRecord {
            owner: "runner:r1".to_string(),
            epoch: 2,
            expires_at: DateTime::<Utc>::UNIX_EPOCH,
        };
        let state = LeaseState::of(&record, LeaseTimes::default(), at(0));
        assert_eq!(state.standing, Standing::Expired);
    }

    #[test]
    fn only_a_stale_lease_may_be_released() {
        let testing = [EntryId::new("q7")];
        let none = release_verdict(None, &[], at(0));
        assert!(none.is_err_and(|why| why.0.contains("no landing lease")));

        let idle = read(0, 1);
        let refused = release_verdict(Some(&idle), &[], at(1)).unwrap_err().0;
        assert!(refused.contains("hub:a:b is alive: it renewed the lease 60s ago."));
        assert!(!refused.contains("under test"));

        let busy = read(0, 2);
        let refused = release_verdict(Some(&busy), &testing, at(2)).unwrap_err().0;
        assert!(refused.contains("and q7 is under test"), "{refused}");

        let stale = read(0, 9);
        assert_eq!(release_verdict(Some(&stale), &testing, at(9)), Ok(&stale));

        let expired = read(0, 30);
        let refused = release_verdict(Some(&expired), &[], at(30)).unwrap_err().0;
        assert!(refused.contains("free to take"), "{refused}");
    }
}
