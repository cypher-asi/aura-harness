//! The third row of a QUEUE entry: its state and when, as people say
//! it (`components::relative_time`): `queued 3 minutes ago`, `parked ·
//! queued 3 minutes ago`, `testing · 2 min` (from when it last started,
//! else when it was queued), `testing in batch of 3 · 2 min` while more
//! entries run with it, `landed 5 minutes ago · merge b9905703`, `failed
//! 5 minutes ago · attempt 2`. Each says how long until it reads
//! differently, so the tab redraws then.

use crate::components::{parse_time, relative_time, relative_time_changes};
use crate::events::{MergeEntryView, MergeStateView};
use chrono::{DateTime, Local};
use std::time::Duration;

/// `at` as said now, when it is given: relative, or as sent, cut to its
/// minutes, when it does not parse. Notes in `due` when it next changes.
fn said_at(at: Option<&str>, now: &DateTime<Local>, due: &mut Option<Duration>) -> Option<String> {
    let at = at.map(str::trim).filter(|at| !at.is_empty())?;
    let Some(time) = parse_time(at) else {
        let sent = at.chars().take(16).collect::<String>();
        return Some(sent.replace('T', " "));
    };
    if let Some(next) = relative_time_changes(&time, now) {
        *due = Some(due.map_or(next, |soonest| soonest.min(next)));
    }
    Some(relative_time(&time, now))
}

/// How long a merge has run since `since`: `under a minute`, `2 min`,
/// `1 h 5 min`, `3 d`. Notes in `due` the next minute, when it reads otherwise.
fn running_for(
    since: Option<&str>,
    now: &DateTime<Local>,
    due: &mut Option<Duration>,
) -> Option<String> {
    let time = parse_time(since?)?;
    let secs = now.signed_duration_since(time).num_seconds().max(0);
    let next = Duration::from_secs(u64::try_from(60 - secs % 60).unwrap_or(60));
    *due = Some(due.map_or(next, |soonest| soonest.min(next)));
    let (days, hours, minutes) = (secs / 86_400, secs % 86_400 / 3600, secs % 3600 / 60);
    Some(match (days, hours, minutes) {
        (0, 0, 0) => "under a minute".to_string(),
        (0, 0, m) => format!("{m} min"),
        (0, h, 0) => format!("{h} h"),
        (0, h, m) => format!("{h} h {m} min"),
        (d, _, _) => format!("{d} d"),
    })
}

/// `word`, then `said` after a space when there is one.
fn with(word: &str, said: Option<String>) -> String {
    said.map_or_else(|| word.to_string(), |said| format!("{word} {said}"))
}

/// Row 3 of `entry`: its state and timing, `running` entries running
/// now (more than one a batch), and how long until it reads differently.
pub(super) fn state_text(
    entry: &MergeEntryView,
    running: usize,
    now: &DateTime<Local>,
) -> (String, Option<Duration>) {
    let mut due = None;
    let queued = || Some(entry.queued_at.as_str());
    let finished = entry.finished_at.as_deref();
    let text = match entry.state {
        MergeStateView::Queued => {
            let queued = with("queued", said_at(queued(), now, &mut due));
            if entry.parked {
                format!("parked · {queued}")
            } else {
                queued
            }
        }
        MergeStateView::Running => {
            let since = entry.started_at.as_deref().or_else(queued);
            let batch = if running > 1 {
                format!("testing in batch of {running}")
            } else {
                "testing".to_string()
            };
            let ran = running_for(since, now, &mut due);
            ran.map_or_else(|| batch.clone(), |ran| format!("{batch} · {ran}"))
        }
        MergeStateView::Merged => {
            let landed = with("landed", said_at(finished, now, &mut due));
            match entry.merged.as_deref().filter(|sha| !sha.trim().is_empty()) {
                Some(sha) => format!("{landed} · merge {}", sha.trim()),
                None => landed,
            }
        }
        MergeStateView::Failed => {
            let failed = with("failed", said_at(finished, now, &mut due));
            if entry.attempts > 1 {
                format!("{failed} · attempt {}", entry.attempts)
            } else {
                failed
            }
        }
        MergeStateView::Superseded => with("superseded", said_at(finished, now, &mut due)),
    };
    (text, due)
}
