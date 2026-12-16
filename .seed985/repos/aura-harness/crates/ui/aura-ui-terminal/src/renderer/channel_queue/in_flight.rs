//! QUEUE's `IN FLIGHT` section, docked under the list and over the
//! target's row (see `target`): every waiting
//! and running merge with a bar of how far along it is, drawn as the
//! app's info documents draw bars (`Info::bar`), under a rule in the
//! panel's border color that parts it from the list:
//!
//! ```text
//! ├──────────────────────────────────────────────────────┤
//!   IN FLIGHT  1 testing · 2 waiting
//!   ◐ queue-tab-live-rus271   4 min · ~6 min left
//!     test     ████████░░░░░░░░░░░░ 812/2115 tests
//!   ● fix-parser-rus201       #1 in line
//!     waiting  ░░░░░░░░░░░░░░░░░░░░ starts in ~6 min
//! ```
//!
//! A running merge's bar counts its steps by their usual times
//! ([`MergeLiveView::progress_at`]); it reads its time so far, and the
//! time left when an estimate can be made, or `longer than usual` once a
//! step ran past its usual time; its marker is the spinner until it goes
//! silent (`StatusDot::Failed` then). A waiting one has an empty bar, its
//! place in line and when it should start, or why it waits. The section
//! takes at most a third of the panel; past that, `and N more`. While a
//! merge runs the tab redraws every second, so its time and bar move.

use super::rows::title;
use super::QueueLook;
use crate::components::{Info, StatusDot, Value};
use crate::events::{MergeLiveView, MergeQueueView};
use crate::renderer::chrome::{pad_sides, render_divider};
use crate::Theme;
use aura_ui_widgets::zui_look::cell_lines;
use ratatui::layout::Rect;
use ratatui::text::Line;
use ratatui::Frame;
use std::time::Duration;

/// The fewest rows the section takes: its heading and one merge.
const LEAST_ROWS: u16 = 3;
/// How often a running merge's time and bar are drawn again.
const TICK: Duration = Duration::from_secs(1);

/// Draw the section at the bottom of `inner`, the inside of the panel
/// bordered by `panel`, when a merge is in flight, with a rule on the
/// row above it; the rows left above that, and when it next needs
/// drawing. Without the section there is no rule.
pub(super) fn draw(
    frame: &mut Frame,
    (panel, inner): (Rect, Rect),
    theme: &Theme,
    (queue, look): (&MergeQueueView, QueueLook<'_>),
) -> (Rect, Option<Duration>) {
    let most = inner.height / 3;
    if queue.live.is_empty() || most < LEAST_ROWS {
        return (inner, None);
    }
    let width = usize::from(pad_sides(inner).width);
    let lines = section_lines(
        queue,
        width,
        theme,
        (look.now.timestamp(), usize::from(most)),
        look.spinner,
    );
    let height = u16::try_from(lines.len()).unwrap_or(u16::MAX).min(most);
    let area = Rect {
        y: inner.bottom() - height,
        height,
        ..inner
    };
    cell_lines::paragraph(frame.buffer_mut(), pad_sides(area), lines, (0, false));
    // `most` is a third of `inner`, so a row is always left for the rule.
    let rule = area.y.saturating_sub(1).max(inner.y);
    render_divider(frame, (panel, inner), rule, theme);
    let left = Rect {
        height: rule - inner.y,
        ..inner
    };
    let ticking = queue.live.iter().any(|live| live.running);
    (left, ticking.then_some(TICK))
}

/// The section's lines, `width` columns wide, at `now` (Unix seconds),
/// in at most `most` rows, a merge under test marked by `spinner` when
/// it turns.
pub(in crate::renderer) fn section_lines(
    queue: &MergeQueueView,
    width: usize,
    theme: &Theme,
    (now, most): (i64, usize),
    spinner: Option<&'static str>,
) -> Vec<Line<'static>> {
    let live = &queue.live;
    let fits = most.saturating_sub(1) / 2;
    let shown = if live.len() > fits {
        most.saturating_sub(2) / 2
    } else {
        live.len()
    };
    let mut info = Info::new(width, theme).side_panel().list_headings();
    info.section("IN FLIGHT", Some(&counts(live)));
    let name_width = live
        .iter()
        .take(shown)
        .map(|live| name(queue, live).chars().count())
        .max()
        .unwrap_or(0);
    for merge in live.iter().take(shown) {
        let glyph = super::merge_marker(dot(queue, merge, now), spinner, theme);
        info.marked(
            glyph,
            (name(queue, merge), name_width),
            &when(queue, merge, now),
        );
        let (label, percent, value) = bar(queue, merge, now);
        info.bar(&label, percent, &value, Value::Quiet);
    }
    if live.len() > shown {
        info.text(&format!("and {} more", live.len() - shown), Value::Quiet);
    }
    info.into_lines()
}

/// `1 testing · 2 waiting`.
fn counts(live: &[MergeLiveView]) -> String {
    let testing = live.iter().filter(|live| live.running).count();
    let waiting = live.len() - testing;
    match (testing, waiting) {
        (0, waiting) => format!("{waiting} waiting"),
        (testing, 0) => format!("{testing} testing"),
        (testing, waiting) => format!("{testing} testing · {waiting} waiting"),
    }
}

/// The merge's title: its branch's last part, as the list shows it.
fn name<'a>(queue: &'a MergeQueueView, live: &'a MergeLiveView) -> &'a str {
    queue
        .entries
        .iter()
        .find(|entry| entry.id == live.id)
        .map_or(live.id.as_str(), title)
}

/// Busy while it runs, failed once it is stuck, waiting in line, hollow
/// when it waits on something else.
fn dot(queue: &MergeQueueView, live: &MergeLiveView, now: i64) -> StatusDot {
    let parked = queue
        .entries
        .iter()
        .any(|entry| entry.id == live.id && entry.parked);
    let stuck = live.quiet_at(now).is_some_and(|quiet| quiet.stuck);
    match (live.running, live.place) {
        (true, _) if stuck => StatusDot::Failed,
        (true, _) => StatusDot::Busy,
        (false, Some(_)) if !parked => StatusDot::Waiting,
        _ => StatusDot::Off,
    }
}

/// Its time: `4 min · ~6 min left`, `12 min · longer than usual`, or
/// `14 min · no word for 12 min` once it went silent; for one waiting,
/// `#2 in line`, or why it waits.
fn when(queue: &MergeQueueView, live: &MergeLiveView, now: i64) -> String {
    if let Some(progress) = live.progress_at(now) {
        let ran = span(progress.elapsed);
        if let Some(quiet) = live.quiet_at(now) {
            return format!("{ran} · {}", quiet.said(live.pulse.as_ref()));
        }
        return match (progress.left, progress.over) {
            (_, true) => format!("{ran} · longer than usual"),
            (Some(left), false) => format!("{ran} · ~{} left", span(left)),
            (None, false) => ran,
        };
    }
    match live.place {
        Some(place) => format!("#{place} in line"),
        None => waits_for(queue, live).unwrap_or_else(|| "waits".to_string()),
    }
}

/// What `live`'s entry waits for, in a sentence, when the hub said.
fn waits_for(queue: &MergeQueueView, live: &MergeLiveView) -> Option<String> {
    queue
        .entries
        .iter()
        .find(|entry| entry.id == live.id)
        .and_then(|entry| entry.waiting.clone())
}

/// The bar's label, how full it is and what follows it: the step under
/// way and its tests (`test`, `812/2115 tests`); for a waiting merge,
/// when it should start, or without an estimate what it waits for.
fn bar(queue: &MergeQueueView, live: &MergeLiveView, now: i64) -> (String, u8, String) {
    let Some(progress) = live.progress_at(now) else {
        let starts = live
            .starts
            .map(|at| format!("starts in ~{}", span((at - now).max(60))))
            .or_else(|| waits_for(queue, live))
            .unwrap_or_default();
        return ("waiting".to_string(), 0, starts);
    };
    let label = progress.stage.unwrap_or_else(|| "starting".to_string());
    let tests = live
        .tests
        .filter(|_| label == "test")
        .map(|(done, total)| format!("{done}/{total} tests"))
        .or_else(|| live.status.clone())
        .unwrap_or_default();
    let percent = (progress.done * 100.0).round().clamp(0.0, 100.0);
    // Within 0..=100, so the cast keeps it whole.
    #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
    let percent = percent as u8;
    (label, percent, tests)
}

/// `secs` as people say a length: `under a minute`, `4 min`, `1 h 5 min`.
pub(in crate::renderer) fn span(secs: i64) -> String {
    let minutes = secs.max(0) / 60;
    match (minutes / 60, minutes % 60) {
        (0, 0) => "under a minute".to_string(),
        (0, m) => format!("{m} min"),
        (h, 0) => format!("{h} h"),
        (h, m) => format!("{h} h {m} min"),
    }
}
