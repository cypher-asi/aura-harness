//! TASKS tab: the work agents did or are doing, grouped under the plan it
//! works on, the groups under the day they last moved on, headed in
//! first-tier capitals as the Archive heads its days. Each plan's header
//! shows its todo progress, then its todos. Work of no listed plan goes
//! last in each day, under `No Plan`. Requests have no row: their todo
//! items are listed, and a task handed out sits one level under the todo
//! or item it does, titled by it. Builds of a todo list the plan no
//! longer has are listed under an earlier round's header (see
//! [`crate::app::tasks`]). Every other row's icon sits under its header's
//! fold arrow.
//!
//! A task, to-do or item is its title in the list's first tier, wrapped
//! over as many rows as it takes (up to [`MAX_NAME_ROWS`]), then a row in
//! the second tier saying who does it and how it stands.
//!
//! [`MAX_NAME_ROWS`]: crate::components::MAX_NAME_ROWS
//!
//! ```text
//!  TODAY
//!  ▾  Auth rework                 1/3
//!  ✓  Add session table
//!  ◐  Write the login handler
//!    ⢎⡱ Write the login handler  → coder
//!  ☐  Wire the middleware
//!  ▸  Build the auth              4/4
//!  ▾  No Plan
//!  ✓  Find the uses  → explorer
//!    ✓  Find the uses  → explorer
//!  ✓  Fix the typo  → coder
//!  YESTERDAY
//!  ▸  Parser cleanup            ✓ 5/5
//! ```

use super::agents::aura_icon;
use super::chrome::{Body, ScrollView};
use super::plans::todo_style;
use super::side_list::{name_style, render_empty, render_hidden, Tone};
use crate::app::days::day_name;
use crate::app::tasks::{TaskList, TaskRow};
use crate::app::{HoverTarget, PanelFocus};
use crate::components::{
    cell_style, content_text, format_ago, list_row, truncate_record_info, wrapped_list_row,
    CellState, StatusIcon, ROW_INSET,
};
use crate::events::{PlanView, TaskState, TaskView, TodoView};
use crate::{App, Theme};
use chrono::{Local, NaiveDate};
use ratatui::{
    layout::Rect,
    style::Modifier,
    text::{Line, Span},
    Frame,
};

/// Label of the header of the tasks that work on no listed plan.
const NO_PLAN: &str = "No Plan";

/// A task's icon: the aura while an agent works on it, else its mark
/// ([`TaskMark::of_task`]).
fn task_icon(task: &TaskView, stale: bool, app: &App, theme: &Theme) -> StatusIcon {
    if task.state == TaskState::Running {
        return aura_icon(app);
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
    let is_focused = app.focus() == PanelFocus::Sandbox;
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

    let body = Body::list(app, area, inner, is_focused);
    app.set_tasks_width(body.width());
    let scroll = app.sync_tasks_scroll(body.visible());
    app.set_task_rows_area(body.rows(), scroll);
    let hovered = match app.hover() {
        Some(HoverTarget::TaskRow(index)) => Some(index),
        _ => None,
    };
    let view = TreeView {
        first: scroll,
        focused: is_focused,
        hovered,
    };
    let (lines, scroll) = task_tree_lines(app.task_list(), view, &body, app, theme);
    body.draw(frame, lines, scroll, theme);
}

/// How a task tree is drawn: where it starts and which row is lit.
#[derive(Debug, Clone, Copy)]
struct TreeView {
    /// First row drawn
    first: usize,
    /// Whether the panel has focus, so the highlighted row is lit
    focused: bool,
    /// Row under the mouse
    hovered: Option<usize>,
}

/// The rows of `list` from `view.first` that fit in `body`, and how much
/// of the list they show.
fn task_tree_lines(
    list: &TaskList,
    view: TreeView,
    body: &Body,
    app: &App,
    theme: &Theme,
) -> (Vec<Line<'static>>, ScrollView) {
    let visible = body.visible();
    let width = body.width();
    let mut lines = Vec::with_capacity(visible);
    // Only the rows on screen are laid out: a heading on one screen row,
    // an item on its title's rows, then its detail.
    for (i, &row) in list.rows().iter().enumerate().skip(view.first) {
        if lines.len() >= visible {
            break;
        }
        let lit = view.focused && i == list.selected();
        let state = CellState::of(lit, view.hovered == Some(i));
        lines.extend(row_lines(list, row, (width, state), app, theme));
        if row.is_item() {
            lines.push(detail::detail_line(list, row, (width, state), app, theme));
        }
    }
    lines.truncate(visible);
    let scroll = ScrollView {
        total: list.total_lines(),
        visible,
        first: list.line_of(view.first),
    };
    (lines, scroll)
}

/// The lines of one row's name, `width` columns wide: a heading's one, or
/// an item's title wrapped over as many as it takes.
fn row_lines(
    list: &TaskList,
    row: TaskRow,
    (width, state): (usize, CellState),
    app: &App,
    theme: &Theme,
) -> Vec<Line<'static>> {
    let depth = row.depth();
    let titles = list.title_rows(row);
    match row {
        TaskRow::Task { task, stale, .. } => list.tasks().get(task).map_or_else(Vec::new, |task| {
            task_lines(task, (&titles, stale), depth, (width, state), app, theme)
        }),
        TaskRow::Todo { plan, todo, .. } => list
            .plans()
            .get(plan)
            .and_then(|plan| plan.todos.get(todo))
            .map_or_else(Vec::new, |todo| {
                todo_lines(todo, &titles, depth, (width, state), theme)
            }),
        TaskRow::Item { task, item, .. } => list.item(task, item).map_or_else(Vec::new, |item| {
            todo_lines(item, &titles, depth, (width, state), theme)
        }),
        TaskRow::Day { day } => vec![day_line(day, width, theme)],
        TaskRow::Plan { plan, open, .. } => {
            let fold = fold_icon(open, theme);
            vec![match plan.and_then(|plan| list.plans().get(plan)) {
                Some(plan) => plan_line(plan, fold, (width, state), theme),
                None => list_row(
                    width,
                    depth,
                    fold,
                    NO_PLAN,
                    cell_style(theme, state, name_style(Tone::Settled, theme)),
                    None,
                ),
            }]
        }
        TaskRow::Round {
            first,
            open,
            progress,
        } => list.tasks().get(first).map_or_else(Vec::new, |first| {
            let fold = fold_icon(open, theme);
            vec![round_line(first, fold, progress, (width, state), theme)]
        }),
    }
}

/// A heading's fold glyph: `▾` while what is under it shows, else `▸`.
fn fold_icon(open: bool, theme: &Theme) -> StatusIcon {
    StatusIcon::new(if open { "▾" } else { "▸" }, theme.colors.muted)
}

/// The header of `day`, from the icon column on, in first-tier capitals
/// as the Archive draws its days. It is named as of now, so `TODAY` turns
/// `YESTERDAY` at midnight with nothing else changing.
fn day_line(day: Option<NaiveDate>, width: usize, theme: &Theme) -> Line<'static> {
    let label = day_name(day, Local::now().date_naive()).to_uppercase();
    let label = truncate_record_info(&label, width.saturating_sub(2 * ROW_INSET));
    Line::from(Span::styled(
        format!("{:ROW_INSET$}{label}", ""),
        content_text(theme),
    ))
}

/// A plan's header: its fold glyph, its name and its todo progress.
fn plan_line(
    plan: &PlanView,
    fold: StatusIcon,
    (width, state): (usize, CellState),
    theme: &Theme,
) -> Line<'static> {
    let (closed, total) = plan.progress();
    // A plan with nothing left to do settles like its todos, marked done;
    // one with no todos yet is still open.
    let open = total == 0 || plan.has_open_todos();
    let tone = Tone::active_if(open);
    let progress = if open {
        format!("{closed}/{total}")
    } else {
        format!("✓ {closed}/{total}")
    };
    list_row(
        width,
        0,
        fold,
        &plan.name,
        cell_style(theme, state, name_style(tone, theme)),
        Some(&progress),
    )
}

/// An earlier round's header: its fold glyph, what its first request
/// asked and its items' progress.
fn round_line(
    first: &TaskView,
    fold: StatusIcon,
    (closed, total): (usize, usize),
    (width, state): (usize, CellState),
    theme: &Theme,
) -> Line<'static> {
    let tone = Tone::active_if(closed < total);
    list_row(
        width,
        0,
        fold,
        first.title.lines().next().unwrap_or(""),
        cell_style(theme, state, name_style(tone, theme)),
        Some(&format!("{closed}/{total}")),
    )
}

/// A handed-out task's rows: its icon and its title, wrapped onto
/// `titles`, with the time it last moved on at the right. Its agent's
/// own checklist is not listed, so no progress either. `stale` when a
/// newer task does its todo instead.
fn task_lines(
    task: &TaskView,
    (titles, stale): (&[String], bool),
    depth: usize,
    (width, state): (usize, CellState),
    app: &App,
    theme: &Theme,
) -> Vec<Line<'static>> {
    let mut name = name_style(Tone::active_if(!task.state.is_closed()), theme);
    if task.state == TaskState::Cancelled {
        name = name.add_modifier(Modifier::CROSSED_OUT);
    }
    // Who does it is on the row under it; the time sits at the right.
    let ago = (task.updated_ms > 0).then(|| format_ago(detail::now_ms(), task.updated_ms));
    wrapped_list_row(
        width,
        depth,
        task_icon(task, stale, app, theme),
        titles,
        cell_style(theme, state, name),
        ago.as_deref(),
    )
}

/// A plan's todo or a task's item: its status dot and its first line,
/// wrapped onto `titles`; who does it is on the row under them.
fn todo_lines(
    todo: &TodoView,
    titles: &[String],
    depth: usize,
    (width, state): (usize, CellState),
    theme: &Theme,
) -> Vec<Line<'static>> {
    wrapped_list_row(
        width,
        depth,
        TaskMark::of_todo(todo).icon(theme),
        titles,
        cell_style(theme, state, todo_style(todo.state, theme)),
        None,
    )
}

mod detail;
mod mark;

use mark::TaskMark;
#[cfg(test)]
mod tests;
