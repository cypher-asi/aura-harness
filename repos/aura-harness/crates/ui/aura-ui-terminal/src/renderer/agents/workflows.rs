//! The agents panel's WORKFLOWS tab: the search row, whose `+` makes a
//! new workflow, then every workflow whose name holds what is typed in
//! it, on two rows, as MEMBERS draws its members: its name with how many
//! steps it has at the right, and how its last run went under it.
//!
//! ```text
//! ⌕  Search workflows                             +
//! ●  nightly-build                           7 nodes
//!    last run ok · 5 minutes ago
//! ○  deploy-hook                             3 nodes
//!    never run
//! ```
//!
//! What starts a workflow and when it runs next are the main area's to
//! say, in its title and opening view, not the list's.
//!
//! The dot is the shared [`StatusDot`]: `Busy` while a run is under way,
//! `Off` (hollow) when disabled, `Failed` when its last run failed, else
//! `Ok`. Only the visible workflows' rows are built, so a long list costs
//! no more to draw than a short one.

use super::{search_row, split_search};
use crate::app::list_search::SearchList;
use crate::app::{AgentsTab, HoverTarget, MenuTarget, WORKFLOW_ROWS};
use crate::components::{relative_time, CellState, StatusDot, StatusIcon};
use crate::events::{WorkflowRunStatus, WorkflowView};
use crate::renderer::chrome::{Body, ScrollView};
use crate::view::{ListItem, ListRow, ListView, RowEnd, SecondRow};
use crate::{App, PaneTab, Theme};
use chrono::{DateTime, Local};
use ratatui::{layout::Rect, Frame};

/// Draw the WORKFLOWS tab into `body`, the inside of the panel bordered
/// by `area`.
pub(super) fn render_workflows(
    frame: &mut Frame,
    area: Rect,
    body: Rect,
    app: &mut App,
    theme: &Theme,
) {
    // Two rows an item, as BENCH: the desktop draws them at its taller
    // two-line item pitch.
    let split = split_search(app, (area, body), WORKFLOW_ROWS, false);
    let rows_area = split.rows;
    let visible = usize::from(rows_area.height) / WORKFLOW_ROWS;
    let new_index = app.workflows().len();
    let add = app.hover() == Some(HoverTarget::WorkflowRow(new_index));
    let (search, plus) = search_row(app, SearchList::Workflows, split.search, Some(add));
    app.set_workflow_areas(rows_area, plus);
    app.sync_workflows_scroll(visible);
    let first = app.workflows_scroll();
    let now = Local::now();
    let shown = app.shown_workflows();
    let rows = shown
        .iter()
        .skip(first)
        .take(visible)
        .filter_map(|&index| {
            let row = app.workflows().get(index)?;
            let item = workflow_item(row, row_state(app, index), &now, theme);
            Some(ListRow::Item(item))
        })
        .collect();
    let text = if app.workflows_loaded() {
        "No workflows yet."
    } else {
        "Loading…"
    };
    let list = ListView {
        rows,
        first,
        total: shown.len(),
        empty: app.workflows().is_empty().then(|| text.to_owned()),
        search: Some(search),
        ..ListView::default()
    };
    let scroll = ScrollView {
        total: shown.len(),
        visible,
        first,
    };
    let body = Body::new(area, rows_area).with_search(split.search);
    let tab = PaneTab::Agents(AgentsTab::Workflows);
    body.draw_rows(frame, app, (tab, list), scroll, theme);
}

/// Whether row `index` is lit: open in the main area; or under the
/// pointer, or its menu open.
fn row_state(app: &App, index: usize) -> CellState {
    let row = app.workflows().get(index);
    let selected = row.is_some_and(|row| app.open_workflow_id() == Some(row.id.as_str()));
    let menu_target = app.context_menu().map(|menu| &menu.target);
    let menu_open = row
        .is_some_and(|row| matches!(menu_target, Some(MenuTarget::Workflow(id)) if *id == row.id));
    let hovered = app.hover() == Some(HoverTarget::WorkflowRow(index)) || menu_open;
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

/// A workflow: its dot, name and how many steps it has at the right end;
/// then, muted, how its last run went.
fn workflow_item(
    row: &WorkflowView,
    state: CellState,
    now: &DateTime<Local>,
    theme: &Theme,
) -> ListItem {
    let dot = workflow_dot(row);
    let icon = StatusIcon::new(dot.glyph(), dot.color(theme));
    ListItem {
        end: Some(RowEnd::Text(nodes_text(row))),
        second: Some(SecondRow {
            guides: String::new(),
            text: last_run_text(row, now),
            color: theme.colors.muted,
        }),
        ..ListItem::new(state, icon, row.name.clone())
    }
}

/// `7 nodes`, or `1 node`.
pub(crate) fn nodes_text(row: &WorkflowView) -> String {
    match row.nodes {
        1 => "1 node".to_string(),
        n => format!("{n} nodes"),
    }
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

/// `last run ok · 5 minutes ago`, or `never run`.
pub(crate) fn last_run_text(row: &WorkflowView, now: &DateTime<Local>) -> String {
    let last = row.last_run.and_then(|run| {
        let at = local_time(run.at_ms)?;
        Some(format!(
            "last run {} · {}",
            run.status.name(),
            relative_time(&at, now)
        ))
    });
    last.unwrap_or_else(|| "never run".to_string())
}

fn local_time(ms: u64) -> Option<DateTime<Local>> {
    let ms = i64::try_from(ms).ok()?;
    DateTime::from_timestamp_millis(ms).map(|utc| utc.with_timezone(&Local))
}
