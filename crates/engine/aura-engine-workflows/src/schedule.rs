//! When a schedule ignition fires, and what to do about fires missed
//! while the app was closed.
//!
//! # Invariants
//!
//! * Pure: the same schedule, state and time give the same answer.
//! * Missed fires are coalesced: however many were missed, at most one
//!   run is started for them ([`CatchUp::RunOnce`], when the latest is no
//!   older than its window), and the rest are reported missed once.
//! * The next fire is always strictly after now, so a tick never fires
//!   the same moment twice.

use aura_core_workflows::CatchUp;
use chrono::{DateTime, Local, TimeZone};
use std::str::FromStr;

/// How late a fire may be and still count as on time rather than missed:
/// a tick or two of the scheduler.
pub const ON_TIME_MS: u64 = 2 * 60 * 1000;

/// Most missed fires counted; past it they count as this many.
const MAX_COUNTED: u32 = 10_000;

/// What a schedule says at a tick.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Tick {
    /// Start a run now, and whether it catches up missed fires
    pub fire: Option<FireKind>,
    /// Fires missed and not run
    pub missed: u32,
    /// When it fires next
    pub next_ms: Option<u64>,
}

/// How a scheduled run was fired.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FireKind {
    OnTime,
    CatchUp,
}

/// Where a schedule's times are read.
#[derive(Debug, Clone, Copy)]
enum Zone {
    /// The system's local time
    Local,
    /// A named IANA zone, such as `Europe/Paris`
    Named(chrono_tz::Tz),
}

/// A five-field cron schedule in a time zone: the system's, or a named
/// IANA one. Fires follow the zone's wall clock across DST: a time that
/// doesn't exist on the day the clocks go forward is skipped that day.
#[derive(Debug, Clone)]
pub struct Schedule {
    schedule: cron::Schedule,
    zone: Zone,
}

impl Schedule {
    /// `cron` (five fields) in `timezone`: the system's when `None`, or
    /// `UTC`.
    ///
    /// # Errors
    /// Why `cron` doesn't parse, or the time zone isn't one of those.
    pub fn new(cron: &str, timezone: Option<&str>) -> Result<Self, String> {
        let zone = match timezone.map(str::trim) {
            None | Some("" | "local") => Zone::Local,
            Some(name) if name.eq_ignore_ascii_case("utc") => Zone::Named(chrono_tz::UTC),
            Some(name) => Zone::Named(name.parse::<chrono_tz::Tz>().map_err(|_| {
                format!("unknown time zone {name}; use an IANA name such as Europe/Paris")
            })?),
        };
        if cron.split_whitespace().count() != 5 {
            return Err("a schedule is a five-field cron".to_string());
        }
        let schedule = cron::Schedule::from_str(&format!("0 {}", cron.trim()))
            .map_err(|error| format!("bad cron {cron:?}: {error}"))?;
        Ok(Self { schedule, zone })
    }

    /// The first fire strictly after `after_ms`.
    #[must_use]
    pub fn next_after(&self, after_ms: u64) -> Option<u64> {
        let after = i64::try_from(after_ms).ok()?;
        let next = match self.zone {
            Zone::Named(zone) => {
                let at = zone.timestamp_millis_opt(after).single()?;
                self.schedule.after(&at).next()?.timestamp_millis()
            }
            Zone::Local => {
                let at: DateTime<Local> = Local.timestamp_millis_opt(after).single()?;
                self.schedule.after(&at).next()?.timestamp_millis()
            }
        };
        u64::try_from(next).ok()
    }

    /// What to do at `now_ms`, the next fire having been due at `due_ms`
    /// (`None` when none was set yet, as when just enabled).
    #[must_use]
    pub fn tick(&self, due_ms: Option<u64>, now_ms: u64, catch_up: CatchUp) -> Tick {
        let next_ms = self.next_after(now_ms);
        let Some(due) = due_ms.filter(|&due| due <= now_ms) else {
            return Tick {
                fire: None,
                missed: 0,
                next_ms: due_ms.or(next_ms),
            };
        };
        let (count, latest) = self.fires_between(due, now_ms);
        if count == 1 && now_ms - latest <= ON_TIME_MS {
            return Tick {
                fire: Some(FireKind::OnTime),
                missed: 0,
                next_ms,
            };
        }
        let catch = match catch_up {
            CatchUp::RunOnce { within_ms } => now_ms - latest <= within_ms,
            CatchUp::Skip => false,
        };
        Tick {
            fire: catch.then_some(FireKind::CatchUp),
            missed: if catch { count - 1 } else { count },
            next_ms,
        }
    }

    /// How many fires fall in `[from_ms, to_ms]`, and the latest of them.
    fn fires_between(&self, from_ms: u64, to_ms: u64) -> (u32, u64) {
        let (mut count, mut latest, mut at) = (1, from_ms, from_ms);
        while let Some(next) = self.next_after(at).filter(|&next| next <= to_ms) {
            if count >= MAX_COUNTED {
                break;
            }
            count += 1;
            latest = next;
            at = next;
        }
        (count, latest)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const MIN: u64 = 60_000;
    const HOUR: u64 = 60 * MIN;
    const WITHIN_HOUR: CatchUp = CatchUp::RunOnce { within_ms: HOUR };

    /// Every hour on the hour, in UTC.
    fn hourly() -> Schedule {
        Schedule::new("0 * * * *", Some("UTC")).unwrap()
    }

    #[test]
    fn a_fire_on_time_runs_and_the_next_is_strictly_later() {
        let s = hourly();
        let due = 10 * HOUR;
        let tick = s.tick(Some(due), due + 30_000, WITHIN_HOUR);
        assert_eq!(
            tick,
            Tick {
                fire: Some(FireKind::OnTime),
                missed: 0,
                next_ms: Some(11 * HOUR)
            }
        );
        assert_eq!(
            s.tick(Some(11 * HOUR), 10 * HOUR + MIN, WITHIN_HOUR).fire,
            None
        );
    }

    #[test]
    fn missed_fires_are_coalesced_into_one_catch_up_within_the_window() {
        let s = hourly();
        // Closed from 10:00 to 15:20: fires at 10, 11, 12, 13, 14 and 15.
        let tick = s.tick(Some(10 * HOUR), 15 * HOUR + 20 * MIN, WITHIN_HOUR);
        assert_eq!(
            tick,
            Tick {
                fire: Some(FireKind::CatchUp),
                missed: 5,
                next_ms: Some(16 * HOUR)
            }
        );
    }

    #[test]
    fn a_latest_miss_older_than_the_window_or_skip_runs_nothing() {
        let daily = Schedule::new("0 9 * * *", Some("UTC")).unwrap();
        let nine = 9 * HOUR;
        let tick = daily.tick(Some(nine), nine + 3 * HOUR, WITHIN_HOUR);
        assert_eq!((tick.fire, tick.missed), (None, 1));
        let tick = hourly().tick(Some(10 * HOUR), 12 * HOUR + 5 * MIN, CatchUp::Skip);
        assert_eq!((tick.fire, tick.missed), (None, 3));
    }

    #[test]
    fn a_named_zone_fires_at_its_own_wall_clock() {
        // 09:00 in Paris on 2026-01-15 (UTC+1) is 08:00 UTC.
        let paris = Schedule::new("0 9 * * *", Some("Europe/Paris")).unwrap();
        let midnight_utc = 1_768_435_200_000; // 2026-01-15T00:00:00Z
        assert_eq!(
            paris.next_after(midnight_utc),
            Some(midnight_utc + 8 * HOUR)
        );
        // In July (UTC+2) it is 07:00 UTC.
        let july = 1_783_987_200_000; // 2026-07-14T00:00:00Z
        assert_eq!(paris.next_after(july), Some(july + 7 * HOUR));
    }

    #[test]
    fn a_new_schedule_waits_for_its_first_fire_and_bad_ones_are_refused() {
        let tick = hourly().tick(None, 10 * HOUR + MIN, WITHIN_HOUR);
        assert_eq!(
            tick,
            Tick {
                fire: None,
                missed: 0,
                next_ms: Some(11 * HOUR)
            }
        );
        assert!(Schedule::new("0 * * *", None).is_err());
        assert!(Schedule::new("0 * * * *", Some("Mars/Olympus")).is_err());
        assert!(Schedule::new("99 * * * *", None).is_err());
    }
}
