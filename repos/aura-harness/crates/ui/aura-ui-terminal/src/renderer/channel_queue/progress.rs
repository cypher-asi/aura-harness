//! What QUEUE says live of a running merge and of the waiting ones, from
//! the queue's estimate of a run (`MergeQueueView::estimate`):
//!
//! - a running merge's progress, under its branch and state:
//!   `█████░░░░░ 45% · ~5 min left` (the time left only once enough runs
//!   were measured);
//! - a waiting merge's place in line, before when it was queued:
//!   `#2 in line · ~12 min wait`, or `next` when it is first and nothing
//!   runs. The wait is left out until enough runs were measured, and
//!   while the queue is held or its target is broken.
//!
//! In a narrow panel the texts give way, longest first: the bar shrinks
//! to [`NARROW_CELLS`], then the time left goes ([`fit`]); the full texts
//! stay in the entry's detail. The bar is muted like the rest of the row:
//! only the dots are colored.
//! Each text moves every few seconds, so a row that shows one redraws
//! within [`LIVE_DUE`].

use crate::components::parse_time;
use crate::events::{MergeEntryView, MergeQueueView, MergeStateView, RunProgress};
use crate::renderer::text::display_width;
use chrono::{DateTime, Local};
use std::time::Duration;

/// Longest a row showing progress or a wait goes without a redraw.
pub(super) const LIVE_DUE: Duration = Duration::from_secs(5);
/// Cells of a progress bar.
const BAR_CELLS: usize = 10;
/// Cells of a progress bar in a narrow panel.
const NARROW_CELLS: usize = 6;
/// A cell of work done.
const SOLID: char = '█';
/// A cell still to do.
const EMPTY: char = '░';

/// Whole seconds from `since` to `now`; `None` when it doesn't parse.
fn secs_since(since: &str, now: &DateTime<Local>) -> Option<u64> {
    let time = parse_time(since)?;
    u64::try_from(now.signed_duration_since(time).num_seconds()).ok()
}

/// How far running `entry` of `queue` has come at `now`; `None` unless it
/// runs and the queue sent an estimate.
pub(super) fn run_progress(
    queue: &MergeQueueView,
    entry: &MergeEntryView,
    now: &DateTime<Local>,
) -> Option<RunProgress> {
    if entry.state != MergeStateView::Running {
        return None;
    }
    let estimate = queue.estimate.as_ref()?;
    let started = entry.started_at.as_deref().unwrap_or(&entry.queued_at);
    let run = secs_since(started, now).unwrap_or(0);
    let step = entry.step.as_ref();
    let in_step = step
        .and_then(|step| secs_since(&step.since, now))
        .unwrap_or(run);
    Some(estimate.progress(step.map(|step| step.key.as_str()), run, in_step))
}

/// About `secs`, in whole minutes rounded up, at least one: `~1 min`,
/// `~12 min`, `~1 h 5 min`.
pub(super) fn about(secs: u64) -> String {
    let minutes = secs.div_ceil(60).max(1);
    match (minutes / 60, minutes % 60) {
        (0, m) => format!("~{m} min"),
        (h, 0) => format!("~{h} h"),
        (h, m) => format!("~{h} h {m} min"),
    }
}

/// The first of `candidates` (longest first) at most `room` columns
/// wide, else the last; empty without any.
pub(super) fn fit(room: usize, candidates: Vec<String>) -> String {
    let last = candidates.len().saturating_sub(1);
    candidates
        .into_iter()
        .enumerate()
        .find(|(at, text)| *at == last || display_width(text) <= room)
        .map(|(_, text)| text)
        .unwrap_or_default()
}

/// `fraction` as `cells` cells, the done ones solid.
pub(super) fn bar(fraction: f64, cells: usize) -> String {
    #[allow(
        clippy::cast_possible_truncation,
        clippy::cast_sign_loss,
        clippy::cast_precision_loss
    )]
    let solid = ((fraction.clamp(0.0, 1.0) * cells as f64).floor() as usize).min(cells);
    let mut bar = String::with_capacity(cells * 3);
    bar.extend(std::iter::repeat_n(SOLID, solid));
    bar.extend(std::iter::repeat_n(EMPTY, cells - solid));
    bar
}

/// Running `entry`'s progress as row 4 starts with it, in `room`
/// columns: `█████░░░░░ 45% · ~5 min left`, narrower as it must be.
pub(super) fn progress_text(
    queue: &MergeQueueView,
    entry: &MergeEntryView,
    now: &DateTime<Local>,
    room: usize,
) -> Option<String> {
    let progress = run_progress(queue, entry, now)?;
    let done = |cells| format!("{} {}%", bar(progress.fraction, cells), progress.percent());
    let mut candidates = Vec::new();
    if queue.estimate.as_ref().is_some_and(|e| e.is_measured()) {
        let left = about(progress.left_secs);
        for cells in [BAR_CELLS, NARROW_CELLS] {
            candidates.push(format!("{} · {left} left", done(cells)));
        }
    }
    candidates.extend([done(BAR_CELLS), done(NARROW_CELLS)]);
    Some(fit(room, candidates))
}

/// Row 4's parts for `entry` of `queue` at `now`, in `room` columns: its
/// progress first when it shows one, then `parts` (its PR and the rest)
/// only when all of them fit after it, as the detail has them all; and
/// the columns before `parts`.
pub(super) fn after_progress(
    (queue, entry): (&MergeQueueView, &MergeEntryView),
    now: &DateTime<Local>,
    room: usize,
    parts: Vec<String>,
) -> (usize, Vec<String>) {
    let Some(progress) = progress_text(queue, entry, now, room) else {
        return (0, parts);
    };
    // The PR's columns start after the progress and its separator.
    let lead = display_width(&progress) + 3;
    let all = parts.join(" · ");
    if parts.is_empty() || lead + display_width(&all) > room {
        return (lead, vec![progress]);
    }
    (lead, vec![progress, all])
}

/// Seconds the merge running in `queue` has left at `now`: 0 when none
/// runs or none says.
fn running_left(queue: &MergeQueueView, now: &DateTime<Local>) -> u64 {
    queue
        .entries
        .iter()
        .find_map(|entry| run_progress(queue, entry, now))
        .map_or(0, |progress| progress.left_secs)
}

/// Waiting `entry`'s place in line at `now`: `#2 in line · ~12 min
/// wait`, `next`; `None` for one with no place (parked, running, done).
/// Says whether it carries a time that moves.
pub(super) fn line_text(
    queue: &MergeQueueView,
    entry: &MergeEntryView,
    now: &DateTime<Local>,
) -> Option<(String, bool)> {
    let position = entry
        .position
        .filter(|_| entry.state == MergeStateView::Queued)?;
    let runs = queue
        .entries
        .iter()
        .any(|entry| entry.state == MergeStateView::Running);
    if position == 1 && !runs {
        return Some(("next".to_string(), false));
    }
    let place = format!("#{position} in line");
    let held = queue.paused.is_some() || queue.broken.is_some();
    let estimate = queue.estimate.as_ref().filter(|e| e.is_measured() && !held);
    let Some(estimate) = estimate else {
        return Some((place, false));
    };
    let wait = estimate.wait_secs(position, running_left(queue, now));
    Some((format!("{place} · {} wait", about(wait)), true))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::events::{MergeStepView, RunEstimateView, StepEstimateView};

    const NOW: &str = "2024-11-27T21:00:00Z";

    fn now() -> DateTime<Local> {
        parse_time(NOW).unwrap()
    }

    /// `secs` before [`NOW`].
    fn ago(secs: i64) -> String {
        (parse_time(NOW).unwrap() - chrono::Duration::seconds(secs)).to_rfc3339()
    }

    fn queue(samples: u32) -> MergeQueueView {
        let step = |key: &str, secs: u64| StepEstimateView {
            key: key.to_string(),
            secs,
            expected_secs: secs,
        };
        let running = MergeEntryView {
            id: "q3".to_string(),
            state: MergeStateView::Running,
            queued_at: ago(900),
            started_at: Some(ago(300)),
            step: Some(MergeStepView {
                key: "testing".to_string(),
                label: "running tests".to_string(),
                since: ago(60),
            }),
            ..MergeEntryView::default()
        };
        let waiting = |id: &str, position: u32| MergeEntryView {
            id: id.to_string(),
            queued_at: ago(120),
            position: Some(position),
            ..MergeEntryView::default()
        };
        MergeQueueView {
            entries: vec![waiting("q5", 2), waiting("q4", 1), running],
            estimate: Some(RunEstimateView {
                steps: vec![
                    step("building", 240),
                    step("testing", 300),
                    step("landing", 60),
                ],
                run_secs: 600,
                samples,
            }),
            ..MergeQueueView::default()
        }
    }

    #[test]
    fn a_bar_fills_a_cell_a_tenth_and_never_overflows() {
        assert_eq!(bar(0.0, 10), "░░░░░░░░░░");
        assert_eq!(bar(0.45, 10), "████░░░░░░");
        assert_eq!(bar(0.99, 10), "█████████░");
        assert_eq!(bar(3.0, 10), "██████████");
        assert_eq!(bar(0.5, 6), "███░░░");
    }

    #[test]
    fn times_are_said_in_whole_minutes_rounded_up() {
        let cases = [
            (0, "~1 min"),
            (59, "~1 min"),
            (61, "~2 min"),
            (3600, "~1 h"),
            (3900, "~1 h 5 min"),
        ];
        for (secs, said) in cases {
            assert_eq!(about(secs), said, "{secs}");
        }
    }

    #[test]
    fn a_running_merge_shows_its_progress_and_its_time_left_once_measured() {
        let queue = queue(5);
        // 60 s into 300 s of tests, then a minute to land: 300 left of 600.
        let said = |queue: &MergeQueueView, room: usize| {
            progress_text(queue, &queue.entries[2], &now(), room)
        };
        assert_eq!(
            said(&queue, 80).as_deref(),
            Some("█████░░░░░ 50% · ~5 min left")
        );
        assert_eq!(
            said(&queue, 24).as_deref(),
            Some("███░░░ 50% · ~5 min left")
        );
        assert_eq!(said(&queue, 20).as_deref(), Some("█████░░░░░ 50%"));
        assert_eq!(said(&queue, 5).as_deref(), Some("███░░░ 50%"), "the least");
        let fresh = self::queue(2);
        assert_eq!(said(&fresh, 80).as_deref(), Some("█████░░░░░ 50%"));
        assert_eq!(progress_text(&queue, &queue.entries[0], &now(), 80), None);
    }

    #[test]
    fn waiting_merges_say_their_place_and_wait() {
        let queue = queue(5);
        let of = |at: usize| line_text(&queue, &queue.entries[at], &now());
        assert_eq!(of(1), Some(("#1 in line · ~5 min wait".to_string(), true)));
        assert_eq!(of(0), Some(("#2 in line · ~15 min wait".to_string(), true)));
        assert_eq!(of(2), None, "running");

        let held = MergeQueueView {
            paused: Some("the user: release".to_string()),
            ..queue.clone()
        };
        assert_eq!(
            line_text(&held, &held.entries[0], &now()),
            Some(("#2 in line".to_string(), false))
        );
        let idle = MergeQueueView {
            entries: queue.entries[..2].to_vec(),
            ..queue.clone()
        };
        assert_eq!(
            line_text(&idle, &idle.entries[1], &now()),
            Some(("next".to_string(), false))
        );
    }
}
