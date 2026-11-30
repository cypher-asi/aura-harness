//! Retention (D6): traces are kept in the copy for [`RETENTION`] after
//! their run started. A run older than that isn't listed, so the pass
//! deletes it from the copy; the local store keeps it.

use super::keys::{run_key, RunPart};
use std::collections::HashMap;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

/// How long a run's traces stay in the copy: 90 days (D6).
pub const RETENTION: Duration = Duration::from_secs(90 * 24 * 60 * 60);

/// When each run started, in Unix milliseconds, where it is known.
#[derive(Debug, Default)]
pub(super) struct RunStarts(HashMap<String, u64>);

impl RunStarts {
    /// The starts named by the `meta/{run}` rows of `trace_runs`.
    pub(super) fn of(runs: &[(Vec<u8>, Vec<u8>)]) -> Self {
        let starts = runs
            .iter()
            .filter_map(|(key, plain)| match run_key(key)? {
                (run, RunPart::Meta) => Some((run.to_string(), meta_start(plain)?)),
                (_, RunPart::Summary) => None,
            })
            .collect();
        Self(starts)
    }

    /// When `run` started: its metadata's start, else the time its id
    /// begins with, else unknown.
    pub(super) fn start(&self, run: &str) -> Option<u64> {
        self.0.get(run).copied().or_else(|| id_start(run))
    }

    /// Whether `run` started before `cutoff_ms`. A run of unknown age is
    /// kept.
    pub(super) fn expired(&self, run: &str, cutoff_ms: u64) -> bool {
        self.start(run).is_some_and(|start| start < cutoff_ms)
    }
}

/// The Unix millisecond before which a run is past `retention` at `now`.
pub(super) fn cutoff_ms(now: SystemTime, retention: Duration) -> u64 {
    let now = now
        .duration_since(UNIX_EPOCH)
        .map_or(0, |since| since.as_millis());
    u64::try_from(now.saturating_sub(retention.as_millis())).unwrap_or(u64::MAX)
}

/// `started_at_ms` of a run's metadata (`RunMeta`).
fn meta_start(plain: &[u8]) -> Option<u64> {
    let meta: serde_json::Value = serde_json::from_slice(plain).ok()?;
    meta.get("started_at_ms")?.as_u64()
}

/// The start time a run id begins with: `{ms:011x}-{suffix}`, as
/// `new_run_id` makes them.
fn id_start(run: &str) -> Option<u64> {
    let (millis, suffix) = run.split_once('-')?;
    let hex = (11..=16).contains(&millis.len()) && millis.bytes().all(|b| b.is_ascii_hexdigit());
    (hex && !suffix.is_empty())
        .then(|| u64::from_str_radix(millis, 16).ok())
        .flatten()
}

#[cfg(test)]
mod tests {
    use super::*;

    const DAY_MS: u64 = 24 * 60 * 60 * 1000;

    fn meta(run: &str, started: u64) -> (Vec<u8>, Vec<u8>) {
        let plain = serde_json::json!({ "run_id": run, "started_at_ms": started });
        (
            format!("meta/{run}").into_bytes(),
            serde_json::to_vec(&plain).unwrap(),
        )
    }

    #[test]
    fn a_start_comes_from_the_metadata_else_the_run_id() {
        let starts = RunStarts::of(&[meta("named", 42), (b"summary/x".to_vec(), b"{}".to_vec())]);
        assert_eq!(starts.start("named"), Some(42));
        assert_eq!(starts.start("0000000abcd-1a2b3c4d"), Some(0xabcd));
        for unknown in ["x", "eval-7", "0000000abcd-", "zzzzzzzzzzz-1a2b3c4d"] {
            assert_eq!(starts.start(unknown), None, "{unknown}");
        }
    }

    #[test]
    fn a_run_past_the_cutoff_expires_and_one_of_unknown_age_does_not() {
        let now = UNIX_EPOCH + Duration::from_millis(200 * DAY_MS);
        let cutoff = cutoff_ms(now, RETENTION);
        assert_eq!(cutoff, 110 * DAY_MS);
        let starts = RunStarts::of(&[meta("old", 100 * DAY_MS), meta("new", 150 * DAY_MS)]);
        assert!(starts.expired("old", cutoff));
        assert!(!starts.expired("new", cutoff));
        assert!(!starts.expired("unknown", cutoff));
    }

    #[test]
    fn a_clock_before_the_retention_cuts_nothing() {
        assert_eq!(cutoff_ms(UNIX_EPOCH, RETENTION), 0);
    }
}
