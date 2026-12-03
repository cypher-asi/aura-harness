//! The third row of a QUEUE entry: its state and when, as people say
//! it (`components::relative_time`): `queued 3 minutes ago`, `#2 in line
//! · ~12 min wait · queued 3 minutes ago` ([`super::progress`]), `parked
//! · queued 3 minutes ago`, `testing · 2 min` (from when it last started,
//! else when it was queued), `running tests · 2 min` once the queue says
//! its step, `testing in batch of 3 · 2 min` or `batch of 3 · building ·
//! 2 min` while more entries run with it, `landed 5 minutes ago · merge
//! b9905703`, `failed 5 minutes ago · attempt 2`. Each says how long
//! until it reads differently, so the tab redraws then.

use super::progress::{fit, line_text, LIVE_DUE};
use crate::components::{parse_time, relative_time, relative_time_changes};
use crate::events::{MergeEntryView, MergeQueueView, MergeStateView};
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

/// Keep `next` in `due` if it comes before the soonest time so far.
fn due_in(due: &mut Option<Duration>, next: Duration) {
    *due = Some(due.map_or(next, |soonest| soonest.min(next)));
}

/// What a running entry is doing: its step when the queue said it, in a
/// batch when `running` (more than one) run together.
fn doing(entry: &MergeEntryView, running: usize) -> String {
    let step = entry
        .step
        .as_ref()
        .map(|step| step.label.trim())
        .filter(|label| !label.is_empty());
    match (step, running > 1) {
        (Some(step), true) => format!("batch of {running} · {step}"),
        (Some(step), false) => step.to_string(),
        (None, true) => format!("testing in batch of {running}"),
        (None, false) => "testing".to_string(),
    }
}

/// Row 3 of running `entry` of `queue`: what it does and for how long,
/// in `room` columns, `running` running together. A step in a batch
/// gives the batch up first; without a step it reads as it always did.
fn running_text(
    (queue, entry): (&MergeQueueView, &MergeEntryView),
    (running, room): (usize, usize),
    now: &DateTime<Local>,
    due: &mut Option<Duration>,
) -> String {
    let since = entry
        .started_at
        .as_deref()
        .or(Some(entry.queued_at.as_str()));
    let batch = doing(entry, running);
    if queue.estimate.is_some() {
        // Its progress bar moves on row 4.
        due_in(due, LIVE_DUE);
    }
    match running_for(since, now, due) {
        Some(ran) if entry.step.is_some() => {
            let alone = doing(entry, 1);
            fit(
                room,
                vec![format!("{batch} · {ran}"), format!("{alone} · {ran}")],
            )
        }
        Some(ran) => format!("{batch} · {ran}"),
        None => batch,
    }
}

/// Row 3 of `entry` of `queue`, in `room` columns: its state and timing,
/// `running` entries running now (more than one a batch), and how long
/// until it reads differently. A place in line, or a step in a batch,
/// leaves out what doesn't fit (when it was queued, the batch) first.
pub(super) fn state_text(
    queue: &MergeQueueView,
    entry: &MergeEntryView,
    (running, room): (usize, usize),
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
            } else if let Some((line, moves)) = line_text(queue, entry, now) {
                if moves {
                    due_in(&mut due, LIVE_DUE);
                }
                fit(room, vec![format!("{line} · {queued}"), line])
            } else {
                queued
            }
        }
        MergeStateView::Running => running_text((queue, entry), (running, room), now, &mut due),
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
