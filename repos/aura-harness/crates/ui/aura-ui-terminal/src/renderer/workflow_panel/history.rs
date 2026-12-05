//! HISTORY's runs: every run of the open workflow, newest first, a list
//! item of two rows each, as a channel's HISTORY lists what happened.
//!
//! ```text
//!  ✓  schedule                2m 05s
//!     09:00 · succeeded
//! ```
//!
//! The first row is the run's outcome icon in the icon column, what
//! started it, and how long it took (or has run) at the right end; the
//! second, muted, is when it started and how it came out. The run the
//! canvas shows is highlighted and the one under the pointer lit; a
//! click opens its detail ([`super::run`]).

use super::{now_ms, outcome, when};
use crate::app::{HoverTarget, WorkflowTab, RUN_ROWS};
use crate::canvas::{duration, Run};
use crate::components::{CellState, StatusIcon};
use crate::renderer::chrome::{Body, ScrollView};
use crate::renderer::side_list::render_empty;
use crate::view::{ListItem, ListRow, ListView, RowEnd, SecondRow};
use crate::{App, PaneTab, Theme};
use ratatui::{layout::Rect, Frame};

/// What HISTORY says before the workflow has run.
pub(in crate::renderer) const NO_RUNS: &str =
    "No runs yet. Each run of this workflow is listed here, newest first; pick one to see how it went.";

/// Draw the runs into `inner`, the body below the tab bar of the panel
/// bordered by `area`.
pub(super) fn render_history(
    frame: &mut Frame,
    (area, inner): (Rect, Rect),
    app: &mut App,
    theme: &Theme,
) {
    let empty = app
        .open_workflow_state()
        .is_none_or(|workflow| workflow.runs.is_empty());
    if empty {
        render_empty(frame, inner, NO_RUNS, theme);
        return;
    }
    let body = Body::items(app, (area, inner), RUN_ROWS);
    let (icons, hovered) = (app.host_icons(), hovered_run(app));
    let Some(workflow) = app.open_workflow_mut() else {
        return;
    };
    let total = workflow.runs.len();
    let fit = (body.visible() / RUN_ROWS).max(1);
    let first = workflow.panel_scroll.min(total.saturating_sub(fit));
    workflow.panel_scroll = first;
    workflow.panel_rows = Some(body.rows());
    let now = now_ms();
    // A run that starts on screen is kept whole; the body clips it.
    let shown = body.visible().div_ceil(RUN_ROWS);
    let rows = (workflow.runs.iter().enumerate().skip(first).take(shown))
        .map(|(index, run)| {
            let state = CellState::of(index == workflow.selected_run, hovered == Some(index));
            ListRow::Item(run_item(run, (state, icons, now), theme))
        })
        .collect();
    let list = ListView {
        rows,
        first,
        total,
        ..ListView::default()
    };
    let scroll = ScrollView {
        total: total * RUN_ROWS,
        visible: body.visible(),
        first: first * RUN_ROWS,
    };
    let tab = PaneTab::Workflow(WorkflowTab::History);
    body.draw_rows(frame, app, (tab, list), scroll, theme);
}

/// The run under the pointer.
fn hovered_run(app: &App) -> Option<usize> {
    match app.hover() {
        Some(HoverTarget::WorkflowRun(index)) => Some(index),
        _ => None,
    }
}

/// `run` as a list item: its outcome icon, what started it and how long
/// it took; then when it started and how it came out.
fn run_item(run: &Run, (state, icons, now): (CellState, bool, u64), theme: &Theme) -> ListItem {
    let (icon, word, color) = outcome(run.status, theme);
    let icon = StatusIcon::new(icon.glyph(icons), color).hosted(icons);
    let started = when(run.started_ms);
    let detail = if started.is_empty() {
        word.to_string()
    } else {
        format!("{started} \u{b7} {word}")
    };
    ListItem {
        end: Some(RowEnd::Text(duration(run.seconds(now)))),
        second: Some(SecondRow {
            guides: String::new(),
            text: detail,
            color: theme.colors.muted,
        }),
        ..ListItem::new(state, icon, run.ignition.clone())
    }
}
