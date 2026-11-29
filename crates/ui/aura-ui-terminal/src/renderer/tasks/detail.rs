//! The second row of each TASKS item, as on MEMBERS: a muted detail under
//! its name, on the same fill, saying who works on it and how it stands.
//!
//! ```text
//!  ▾ Fix the footer                                  ✓ 3/3
//!    plan · 3 of 3 done
//!    ● Ship the footer change                          2m
//!      RUS200 · working
//!      ✓ Update the links
//!        FEN6 · done
//! ```

use super::task_dot;
use crate::app::tasks::{TaskList, TaskRow};
use crate::components::{cell_style, detail_row, CellState, StatusDot, ROW_INSET};
use crate::events::{TaskState, TaskView, TodoState, TodoView};
use crate::{App, Theme};
use ratatui::style::Style;
use ratatui::text::Line;

/// Now, in Unix milliseconds, for how long ago an item moved on.
pub(super) fn now_ms() -> u64 {
    u64::try_from(chrono::Utc::now().timestamp_millis()).unwrap_or(0)
}

/// How a to-do stands, as the shared status dot.
pub(super) const fn todo_dot(state: TodoState) -> StatusDot {
    match state {
        TodoState::Pending => StatusDot::Waiting,
        TodoState::InProgress => StatusDot::Busy,
        TodoState::Completed => StatusDot::Ok,
        TodoState::Cancelled => StatusDot::Off,
    }
}

/// `row`'s second line, `width` columns wide, on the fill of `state`.
pub(super) fn detail_line(
    list: &TaskList,
    row: TaskRow,
    (width, state): (usize, CellState),
    _app: &App,
    theme: &Theme,
) -> Line<'static> {
    let text = detail_text(list, row).unwrap_or_default();
    let cell = cell_style(theme, state, Style::default());
    let fg = if matches!(state, CellState::Selected) {
        theme.colors.on_selection
    } else {
        theme.colors.muted
    };
    let guides = " ".repeat(ROW_INSET * row.depth() + 2);
    let line = detail_row(
        width,
        &guides,
        &text,
        (cell.bg, Style::default().fg(fg)),
        theme,
    );
    owned(line)
}

/// What `row`'s detail says, if it has one.
fn detail_text(list: &TaskList, row: TaskRow) -> Option<String> {
    match row {
        TaskRow::Day { .. } | TaskRow::Plan { .. } | TaskRow::Round { .. } => None,
        TaskRow::Task { task, stale, .. } => {
            list.tasks().get(task).map(|task| task_detail(task, stale))
        }
        TaskRow::Todo { plan, todo, .. } => list
            .plans()
            .get(plan)
            .and_then(|plan| plan.todos.get(todo))
            .map(todo_detail),
        TaskRow::Item { task, item, .. } => list.item(task, item).map(todo_detail),
    }
}

/// `RUS200 · working`, `failed: why`, or who did it and how it ended.
fn task_detail(task: &TaskView, stale: bool) -> String {
    let state = match task.state {
        TaskState::Failed if stale => "failed, done by a newer task".to_string(),
        TaskState::Failed => match task.summary.as_deref().and_then(|s| s.lines().next()) {
            Some(why) => format!("failed: {why}"),
            None => "failed".to_string(),
        },
        state => state_word(task_dot(state)).to_string(),
    };
    with_agent(task.assignee.as_deref(), &state)
}

/// `FEN6 · in progress`, `pending`, `done` or `closed`.
fn todo_detail(todo: &TodoView) -> String {
    with_agent(todo.assignee.as_deref(), state_word(todo_dot(todo.state)))
}

const fn state_word(dot: StatusDot) -> &'static str {
    match dot {
        StatusDot::Waiting => "pending",
        StatusDot::Busy => "working",
        StatusDot::Ok => "done",
        StatusDot::Off => "closed",
        StatusDot::Failed => "failed",
    }
}

fn with_agent(agent: Option<&str>, state: &str) -> String {
    match agent.filter(|agent| !agent.is_empty()) {
        Some(agent) => format!("{agent} · {state}"),
        None => state.to_string(),
    }
}

/// `line` with owned text, so it outlives what it was made from.
fn owned(line: Line<'_>) -> Line<'static> {
    Line::from(
        line.spans
            .into_iter()
            .map(|span| ratatui::text::Span::styled(span.content.into_owned(), span.style))
            .collect::<Vec<_>>(),
    )
}
