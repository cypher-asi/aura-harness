//! TASKS tab: the work agents did or are doing, grouped under the plan it
//! works on, the groups under the day they last moved on, each day under
//! the shared day heading ([`day_heading`]) that HISTORY, QUEUE and the
//! Archive head their days with. Each plan's header
//! shows its todo progress, then its todos. Work of no listed plan goes
//! last in each day, under `No Plan`. Requests have no row: their todo
//! items are listed, and a task handed out sits one level under the todo
//! or item it does, titled by it. Builds of a todo list the plan no
//! longer has are listed under an earlier round's header (see
//! [`crate::app::tasks`]). Every other row's icon sits under its header's
//! fold chevron, the shared one ([`fold_chevron`]).
//!
//! The list is laid out at the two-row pitch of MEMBERS and HISTORY
//! ([`ITEM_ROWS`]), so a front end with taller rows draws the heading and
//! rows in the same place on each of the channel panel's tabs.
//!
//! A task, to-do or item is its title in the list's first tier, wrapped
//! over as many rows as it takes (up to [`MAX_NAME_ROWS`]), then a row in
//! the second tier saying who does it and how it stands.
//!
//! [`MAX_NAME_ROWS`]: crate::components::MAX_NAME_ROWS
//!
//! ```text
//!  ▾  TODAY
//!  ▾  Auth rework                 1/3
//!  ●  Add session table
//!  ◐  Write the login handler
//!    ⢎⡱ Write the login handler  → coder
//!  ☐  Wire the middleware
//!  ▸  Build the auth              4/4
//!  ▾  No Plan
//!  ●  Find the uses  → explorer
//!    ●  Find the uses  → explorer
//!  ●  Fix the typo  → coder
//!  ▾  YESTERDAY
//!  ▸  Parser cleanup            ✓ 5/5
//! ```

use super::agents::aura_icon;
use super::chrome::{Body, ScrollView};
use super::day_heading::day_heading;
use super::side_list::{render_empty, render_hidden, Lit};
use crate::app::tasks::{TaskList, TaskRow};
use crate::app::{HoverTarget, MenuTarget};
use crate::components::{fold_chevron, format_ago, CellState, StatusIcon};
use crate::events::{PlanView, TaskState, TaskView};
use crate::view::{ListItem, ListRow, ListView, RowEnd, SecondRow};
use crate::{App, PaneTab, SidePanelTab, Theme};
use ratatui::{layout::Rect, Frame};

/// The rows an item counts as at the list pitch: its title, then who does
/// it and how it stands. TASKS shares the side panel with MEMBERS and
/// HISTORY, whose items are two rows too, so at a front end's taller pitch
/// every tab's rows are as tall and switching tabs leaves the day
/// headings and rows where they were.
const ITEM_ROWS: usize = 2;

/// Label of the header of the tasks that work on no listed plan.
const NO_PLAN: &str = "No Plan";

/// A task's icon: the aura while an agent works on it, else its mark
/// ([`TaskMark::of_task`]).
fn task_icon(task: &TaskView, stale: bool, app: &App, theme: &Theme) -> StatusIcon {
    if task.state == TaskState::Running {
        return aura_icon(app, theme);
    }
    TaskMark::of_task(task.state, stale).icon(theme)
}

/// The mark of an item or task no longer tracked and not proved done.
pub(super) const CLOSED_MARK: &str = "–";

/// Draw the plans and tasks into `inner`, the body below the tab bar of
/// the panel bordered by `area`.
pub(super) fn render_tasks(
    frame: &mut Frame,
    area: Rect,
    inner: Rect,
    app: &mut App,
    theme: &Theme,
) {
    let list = app.task_list();
    if list.rows().is_empty() {
        // Hidden tasks are named first: the plans are left out with them.
        if list.hidden() > 0 {
            render_hidden(frame, inner, ("tasks", list.hidden()), theme);
        } else if list.hidden_plans() > 0 {
            render_hidden(frame, inner, ("plans", list.hidden_plans()), theme);
        } else if app.sandbox().is_remote() && app.machine_asleep() {
            let text = "The machine is asleep; its plans show when it wakes.";
            render_empty(frame, inner, text, theme);
        } else {
            render_empty(frame, inner, "No tasks yet.", theme);
        }
        return;
    }

    let body = Body::items(app, (area, inner), ITEM_ROWS);
    app.set_tasks_width(body.width());
    let scroll = app.sync_tasks_scroll(body.visible());
    app.set_task_rows_area(body.rows(), scroll);
    let hovered = match app.hover() {
        Some(HoverTarget::TaskRow(index)) => Some(index),
        _ => None,
    };
    let menu_open = matches!(
        app.context_menu().map(|menu| &menu.target),
        Some(MenuTarget::Task(_))
    );
    let view = TreeView {
        first: scroll,
        lit: Lit::new(hovered, (app.task_list().selected(), menu_open)),
    };
    let (rows, scroll) = task_rows(app.task_list(), view, &body, app, theme);
    let list = ListView {
        rows,
        first: view.first,
        total: app.task_list().rows().len(),
        ..ListView::default()
    };
    let tab = PaneTab::Side(SidePanelTab::Tasks);
    body.draw_rows(frame, app, (tab, list), scroll, theme);
}

/// How a task tree is drawn: where it starts and which rows are lit.
#[derive(Debug, Clone, Copy)]
struct TreeView {
    /// First row drawn
    first: usize,
    lit: Lit,
}

/// The rows of `list` from `view.first` that fit in `body`, and how much
/// of the list they show. A row that starts on screen is kept whole; the
/// body clips it where the panel ends.
fn task_rows(
    list: &TaskList,
    view: TreeView,
    body: &Body,
    app: &App,
    theme: &Theme,
) -> (Vec<ListRow>, ScrollView) {
    let visible = body.visible();
    let mut used = 0;
    let mut rows = Vec::new();
    for (i, &row) in list.rows().iter().enumerate().skip(view.first) {
        if used >= visible {
            break;
        }
        let state = view.lit.state(i, false);
        rows.push(row_item(list, row, state, app, theme));
        used += list.lines_of(row);
    }
    let scroll = ScrollView {
        total: list.total_lines(),
        visible,
        first: list.line_of(view.first),
    };
    (rows, scroll)
}

/// `row` as the list shows it.
fn row_item(list: &TaskList, row: TaskRow, state: CellState, app: &App, theme: &Theme) -> ListRow {
    let depth = row.depth();
    match row {
        TaskRow::Day { day, open } => {
            ListRow::Heading(day_heading(day, open, state == CellState::Hovered))
        }
        TaskRow::Plan { plan, open, .. } => {
            let fold = fold_icon(open, app, theme);
            ListRow::Item(match plan.and_then(|plan| list.plans().get(plan)) {
                Some(plan) => plan_item(plan, fold, state, theme),
                None => ListItem::new(state, fold, NO_PLAN),
            })
        }
        TaskRow::Round {
            first,
            open,
            progress,
        } => list.tasks().get(first).map_or_else(
            || ListRow::Blank,
            |first| {
                ListRow::Item(round_item(
                    first,
                    fold_icon(open, app, theme),
                    progress,
                    state,
                    theme,
                ))
            },
        ),
        TaskRow::Task { .. } | TaskRow::Todo { .. } | TaskRow::Item { .. } => {
            ListRow::Item(task_item(list, row, depth, state, app, theme))
        }
    }
}

/// A plan's or round's fold chevron: the shared one ([`fold_chevron`]),
/// open while what is under it shows, the front end's own icon when it
/// draws icons.
fn fold_icon(open: bool, app: &App, theme: &Theme) -> StatusIcon {
    fold_chevron(open, app.host_icons(), theme)
}

/// A plan's header: its fold glyph, its name and its todo progress, with
/// the share of its step under way while it is open.
fn plan_item(plan: &PlanView, fold: StatusIcon, state: CellState, _theme: &Theme) -> ListItem {
    let (closed, total) = plan.progress();
    let open = total == 0 || plan.has_open_todos();
    let progress = if open {
        plan.progress_label()
    } else {
        format!("✓ {closed}/{total}")
    };
    let mut item = ListItem::new(state, fold, &plan.name);
    item.end = Some(RowEnd::Text(progress));
    item
}

/// An earlier round's header.
fn round_item(
    first: &TaskView,
    fold: StatusIcon,
    (closed, total): (usize, usize),
    state: CellState,
    _theme: &Theme,
) -> ListItem {
    let title = first.title.lines().next().unwrap_or("");
    let mut item = ListItem::new(state, fold, title);
    item.end = Some(RowEnd::Text(format!("{closed}/{total}")));
    item
}

/// A task, to-do or item: its title wrapped over as many rows as it
/// takes, then who does it and how it stands.
fn task_item(
    list: &TaskList,
    row: TaskRow,
    depth: usize,
    state: CellState,
    app: &App,
    theme: &Theme,
) -> ListItem {
    let titles = list.title_rows(row);
    let name = titles.first().cloned().unwrap_or_default();
    let (icon, end) = item_mark(list, row, app, theme);
    let mut item = ListItem::new(state, icon, name);
    item.depth = depth;
    item.titles = titles;
    item.end = end.map(RowEnd::Text);
    item.plain_second = true;
    item.second = detail::detail_text(list, row).map(|text| SecondRow {
        guides: "  ".repeat(depth),
        text,
        color: theme.colors.muted,
    });
    item
}

/// The icon and the time at the right.
fn item_mark(
    list: &TaskList,
    row: TaskRow,
    app: &App,
    theme: &Theme,
) -> (StatusIcon, Option<String>) {
    match row {
        TaskRow::Task { task, stale, .. } => list.tasks().get(task).map_or_else(
            || (StatusIcon::new("", theme.colors.muted), None),
            |task| {
                let ago =
                    (task.updated_ms > 0).then(|| format_ago(detail::now_ms(), task.updated_ms));
                (task_icon(task, stale, app, theme), ago)
            },
        ),
        TaskRow::Todo { plan, todo, .. } => {
            let icon = list
                .plans()
                .get(plan)
                .and_then(|plan| plan.todos.get(todo))
                .map_or_else(
                    || StatusIcon::new("", theme.colors.muted),
                    |todo| TaskMark::of_todo(todo).icon(theme),
                );
            (icon, None)
        }
        TaskRow::Item { task, item, .. } => {
            let icon = list.item(task, item).map_or_else(
                || StatusIcon::new("", theme.colors.muted),
                |item| TaskMark::of_todo(item).icon(theme),
            );
            (icon, None)
        }
        TaskRow::Day { .. } | TaskRow::Plan { .. } | TaskRow::Round { .. } => {
            (StatusIcon::new("", theme.colors.muted), None)
        }
    }
}

mod detail;

use crate::components::TaskMark;
#[cfg(test)]
mod mark_tests;
#[cfg(test)]
mod tests;
