//! One merge of the to-do drawer on its rows: the merge queue's own work
//! beside the agents' items, owned by its runner (`MQ`).
//!
//! ```text
//! ⠋  Land #424 live-queue-tab-rus271 (q830)
//!    MQ · test 812/2115 · 4m
//! ●  Land fix-parser-rus201 (q831)
//!    MQ · #2 in line · ~14 min
//! ```
//!
//! A merge under test is marked by the spinner, as a working member is.
//! The second row says how it stands: `test 812/2115 · 4m` under test (its
//! step, its tests while it counts them, how long it has run), `#2 in
//! line · ~14 min` waiting, `parked: <why>`, `landed d9f9a91d`, and in
//! `error` `failed: <reason>` or, for a run silent past
//! `aura_ui::events::STUCK_AFTER`, `no word for 12 min`.

use super::item::short_duration;
use crate::components::{
    cell_style, content_text, detail_row, list_secondary, parse_time, wrap_name, wrapped_list_row,
    CellState, StatusDot, StatusIcon,
};
use crate::events::{pr_number, MergeEntryView, MergeLiveView, MergeStateView};
use crate::Theme;
use ratatui::style::Style;
use ratatui::text::Line;
use std::time::Duration;

/// The runner's code on a merge's second row.
const OWNER: &str = "MQ";

/// A merge's rows, each `room` columns wide, at `now` (Unix seconds),
/// with `live` how its run does when the queue follows it; one under
/// test is marked by `spinner` when it turns. Where the front end draws
/// icons (`icons`), the marker is centred across the icon column.
pub(super) fn merge_lines(
    entry: &MergeEntryView,
    live: Option<&MergeLiveView>,
    (room, now): (usize, i64),
    (spinner, icons): (Option<&'static str>, bool),
    theme: &Theme,
) -> Vec<Line<'static>> {
    let stuck = live
        .and_then(|live| live.quiet_at(now))
        .filter(|quiet| quiet.stuck);
    let dot = match entry.state {
        MergeStateView::Running if stuck.is_some() => StatusDot::Failed,
        MergeStateView::Running => StatusDot::Busy,
        MergeStateView::Queued => StatusDot::Waiting,
        MergeStateView::Merged => StatusDot::Ok,
        MergeStateView::Failed => StatusDot::Failed,
        MergeStateView::Superseded => StatusDot::Off,
    };
    let (glyph, color) = crate::renderer::channel_queue::merge_marker(dot, spinner, theme);
    let icon = StatusIcon::new(glyph, color).hosted(icons);
    let cell = cell_style(theme, CellState::Normal, content_text(theme));
    let mut lines = wrapped_list_row(room, 0, icon, &merge_text(entry, room), cell, None);
    let (said, bad) = match stuck {
        Some(quiet) => (format!("no word for {} min", quiet.secs / 60), true),
        None => state(entry, live, now),
    };
    let style = if bad {
        Style::default().fg(theme.colors.error)
    } else {
        list_secondary(theme)
    };
    let detail = format!("{OWNER} · {said}");
    lines.push(detail_row(room, "", &detail, (None, style), theme));
    lines
}

/// A merge's first row wrapped beside its marker in `room` columns:
/// `Land #424 live-queue-tab-rus271 (q830)`.
pub(super) fn merge_text(entry: &MergeEntryView, room: usize) -> Vec<String> {
    let pr = entry
        .pr
        .as_deref()
        .and_then(pr_number)
        .map(|number| format!("#{number} "))
        .unwrap_or_default();
    let name = crate::renderer::channel_queue::title(entry);
    wrap_name(room, 0, &format!("Land {pr}{name} ({})", entry.id), 0)
}

/// How `entry` stands at `now`, and whether that reads as trouble.
fn state(entry: &MergeEntryView, live: Option<&MergeLiveView>, now: i64) -> (String, bool) {
    match entry.state {
        MergeStateView::Running => (running(entry, live, now), false),
        MergeStateView::Queued if entry.parked => {
            let why = entry.detail.as_deref().unwrap_or("waits for the target");
            (format!("parked: {}", first_line(why)), false)
        }
        MergeStateView::Queued => (waiting(live, now), false),
        MergeStateView::Merged => match entry.merged.as_deref() {
            Some(sha) if !sha.trim().is_empty() => (format!("landed {}", sha.trim()), false),
            _ => ("landed".to_string(), false),
        },
        MergeStateView::Failed => {
            let why = entry.detail.as_deref().unwrap_or("it did not land");
            (format!("failed: {}", first_line(why)), true)
        }
        MergeStateView::Superseded => ("superseded by a later push".to_string(), false),
    }
}

/// `test 812/2115 · 4m`: the step under way, its tests while it counts
/// them, and how long the run has gone.
fn running(entry: &MergeEntryView, live: Option<&MergeLiveView>, now: i64) -> String {
    let step = live
        .and_then(MergeLiveView::open_stage)
        .map_or_else(|| "testing".to_string(), |stage| stage.stage.clone());
    let tests = live
        .and_then(|live| live.tests)
        .filter(|(_, total)| *total > 0 && step == "test")
        .map(|(done, total)| format!(" {done}/{total}"))
        .unwrap_or_default();
    let started = live.and_then(|live| live.started).or_else(|| {
        let at = entry.started_at.as_deref().and_then(parse_time)?;
        Some(at.timestamp())
    });
    match started {
        Some(started) => {
            let ran = Duration::from_secs(u64::try_from(now - started).unwrap_or(0));
            format!("{step}{tests} · {}", short_duration(ran))
        }
        None => format!("{step}{tests}"),
    }
}

/// `#2 in line · ~14 min`: its place among those free to run, and when it
/// should start.
fn waiting(live: Option<&MergeLiveView>, now: i64) -> String {
    let Some(place) = live.and_then(|live| live.place) else {
        return "queued".to_string();
    };
    let starts = live
        .and_then(|live| live.starts)
        .map(|at| (at - now).max(0) / 60)
        .map(|minutes| format!(" · ~{} min", minutes.max(1)))
        .unwrap_or_default();
    format!("#{place} in line{starts}")
}

fn first_line(text: &str) -> &str {
    text.lines().next().unwrap_or_default().trim()
}
