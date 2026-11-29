//! The agents panel's WORKFLOWS tab: every workflow on two rows, as
//! MEMBERS draws its members, and "+ New workflow" pinned to the bottom.
//!
//! ```text
//! ●  nightly-build  schedule · every 1h   next 14:00
//!    last run ok · 5 minutes ago · 7 nodes
//! ○  deploy-hook    webhook                        —
//!    never run · 3 nodes
//! +  New workflow
//! ```
//!
//! The dot is the shared [`StatusDot`]: `Busy` while a run is under way,
//! `Off` (hollow) when disabled, `Failed` when its last run failed, else
//! `Ok`. Only the visible workflows' rows are built, so a long list costs
//! no more to draw than a short one.

use super::{draw_list, split_pinned_items};
use crate::app::{HoverTarget, PanelFocus, WORKFLOW_ROWS};
use crate::components::{
    cell_style, detail_row, list_row, list_row_with_detail, relative_time, CellState, StatusDot,
    StatusIcon,
};
use crate::events::{WorkflowRunStatus, WorkflowView};
use crate::renderer::chrome::ScrollView;
use crate::renderer::side_list::empty_line;
use crate::{App, Theme};
use chrono::{DateTime, Local};
use ratatui::{layout::Rect, style::Style, text::Line, Frame};

/// Draw the WORKFLOWS tab into `body`, the inside of the panel bordered
/// by `area`.
pub(super) fn render_workflows(
    frame: &mut Frame,
    area: Rect,
    body: Rect,
    app: &mut App,
    theme: &Theme,
) {
    let focused = app.focus() == PanelFocus::Swarm;
    // Two rows an item, as BENCH: the desktop draws them at its taller
    // two-line item pitch.
    let (rows_area, pinned_row) = split_pinned_items(app, area, body, WORKFLOW_ROWS);
    let visible = usize::from(rows_area.height) / WORKFLOW_ROWS;
    app.set_workflow_areas(rows_area, pinned_row);
    app.sync_workflows_scroll(visible);
    let first = app.workflows_scroll();
    let now = Local::now();
    let width = usize::from(body.width);
    let lines: Vec<Line<'static>> = if app.workflows().is_empty() {
        let text = if app.workflows_loaded() {
            "No workflows yet."
        } else {
            "Loading…"
        };
        vec![empty_line(text, body.width, theme)]
    } else {
        app.workflows()
            .iter()
            .enumerate()
            .skip(first)
            .take(visible)
            .flat_map(|(index, row)| {
                let state = row_state(app, index, focused);
                workflow_rows(row, (width, state), &now, theme)
            })
            .collect()
    };
    let new_index = app.workflows().len();
    let cell = cell_style(
        theme,
        row_state(app, new_index, focused),
        Style::default().fg(theme.colors.muted),
    );
    let icon = StatusIcon::new("+", cell.text.fg.unwrap_or(theme.colors.muted));
    let new_row = list_row(width, 0, icon, "New workflow", cell, None);
    let view = ScrollView {
        total: app.workflows().len(),
        visible,
        first,
    };
    let pinned = Some((pinned_row, new_row));
    draw_list(
        frame,
        (area, rows_area),
        lines,
        pinned,
        view,
        theme,
        focused,
    );
}

/// Whether row `index` is lit: highlighted while the panel is focused,
/// else open in the main area; or under the pointer.
fn row_state(app: &App, index: usize, focused: bool) -> CellState {
    let selected = if focused {
        app.selected_workflow() == index
    } else {
        app.workflows()
            .get(index)
            .is_some_and(|row| app.open_workflow_id() == Some(row.id.as_str()))
    };
    let hovered = app.hover() == Some(HoverTarget::WorkflowRow(index));
    CellState::of(selected, hovered)
}

/// The shared dot for `row`'s state.
pub(crate) fn workflow_dot(row: &WorkflowView) -> StatusDot {
    let failed = row
        .last_run
        .is_some_and(|run| run.status == WorkflowRunStatus::Failed);
    match (row.running, row.enabled, failed) {
        (true, _, _) => StatusDot::Busy,
        (false, false, _) => StatusDot::Off,
        (false, true, true) => StatusDot::Failed,
        (false, true, false) => StatusDot::Ok,
    }
}

/// A workflow's two rows: its dot, name, what starts it and when it runs
/// next; then, muted, how its last run went and how many steps it has.
fn workflow_rows(
    row: &WorkflowView,
    (width, state): (usize, CellState),
    now: &DateTime<Local>,
    theme: &Theme,
) -> [Line<'static>; 2] {
    let dot = workflow_dot(row);
    let icon = StatusIcon::new(dot.glyph(), dot.color(theme));
    let cell = cell_style(theme, state, Style::default().fg(theme.colors.foreground));
    let ignition = ignition_text(row);
    let next = next_run_text(row, now);
    let name_row = list_row_with_detail(
        width,
        0,
        icon,
        (&row.name, Some(&ignition)),
        cell,
        Some(&next),
    );
    let muted = cell_style(theme, state, Style::default().fg(theme.colors.muted));
    let detail = detail_row(
        width,
        "",
        &last_run_text(row, now),
        (muted.bg, muted.text),
        theme,
    );
    [name_row, detail]
}

/// `schedule · every 1h`, or the kind alone with no label.
pub(crate) fn ignition_text(row: &WorkflowView) -> String {
    let kind = row.ignition.name();
    if row.ignition_label.is_empty() {
        kind.to_string()
    } else {
        format!("{kind} · {}", row.ignition_label)
    }
}

/// `next 14:00` today, `next Nov 29` later, `—` with no next run.
pub(crate) fn next_run_text(row: &WorkflowView, now: &DateTime<Local>) -> String {
    let Some(next) = row.next_run_ms.and_then(local_time) else {
        return "—".to_string();
    };
    if next.date_naive() == now.date_naive() {
        format!("next {}", next.format("%H:%M"))
    } else {
        format!("next {}", next.format("%b %-d"))
    }
}

/// `last run ok · 5 minutes ago · 7 nodes`, or `never run · 7 nodes`.
pub(crate) fn last_run_text(row: &WorkflowView, now: &DateTime<Local>) -> String {
    let nodes = match row.nodes {
        1 => "1 node".to_string(),
        n => format!("{n} nodes"),
    };
    let last = row.last_run.and_then(|run| {
        let at = local_time(run.at_ms)?;
        Some(format!(
            "last run {} · {}",
            run.status.name(),
            relative_time(&at, now)
        ))
    });
    match last {
        Some(last) => format!("{last} · {nodes}"),
        None => format!("never run · {nodes}"),
    }
}

fn local_time(ms: u64) -> Option<DateTime<Local>> {
    let ms = i64::try_from(ms).ok()?;
    DateTime::from_timestamp_millis(ms).map(|utc| utc.with_timezone(&Local))
}
