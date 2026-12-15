//! One item of the to-do drawer on its rows: its marker and text,
//! wrapped, then the agent it was given to and how that agent is doing,
//! else the item's state.

use crate::app::TodoAgent;
use crate::components::{
    cell_style, content_text, detail_row, list_secondary, wrap_name, wrapped_list_row, CellState,
    StatusDot, StatusIcon,
};
use crate::events::{TodoState, TodoView};
use crate::Theme;
use ratatui::text::Line;
use std::time::Duration;

/// An item's rows, each `room` columns wide, on the list row the members
/// use: ` ◐  Fix the redirect`, its text wrapped under the title, then
/// under the title and in the second tier, [`detail`]: `FEN6 · working 4m`.
/// Where the front end draws icons (`icons`), the dot is centred across
/// the icon column, under the chevrons of the header and "Finished
/// to-dos".
#[cfg(test)]
pub(super) fn item_lines(
    todo: &TodoView,
    agent: Option<&TodoAgent>,
    at: (usize, bool),
    theme: &Theme,
) -> Vec<Line<'static>> {
    grouped_lines(todo, agent, at, theme, None)
}

pub(super) fn grouped_lines(
    todo: &TodoView,
    agent: Option<&TodoAgent>,
    (room, icons): (usize, bool),
    theme: &Theme,
    heading: Option<String>,
) -> Vec<Line<'static>> {
    let dot = item_dot(todo);
    let icon = StatusIcon::new(dot.glyph(), dot.color(theme)).hosted(icons);
    let names = item_text(todo, room);
    let cell = cell_style(theme, CellState::Normal, content_text(theme));
    let mut lines = wrapped_list_row(room, 0, icon, &names, cell, None);
    let mut status = detail(todo, agent);
    if let Some(title) = heading {
        status = if agent.is_none() && todo.blocked_by.is_none() {
            title
        } else {
            format!("{title} · {status}")
        };
    }
    lines.push(detail_row(
        room,
        "",
        &status,
        (None, list_secondary(theme)),
        theme,
    ));
    lines
}

/// An item's text wrapped beside its marker, in `room` columns: at least
/// one row, at most [`MAX_NAME_ROWS`].
pub(super) fn item_text(todo: &TodoView, room: usize) -> Vec<String> {
    wrap_name(room, 0, &todo.content, 0)
}

/// A to-do does not fold, so its mark is a status dot: half-filled while
/// under way, filled when proved done, filled and muted while it waits,
/// hollow when it was closed or dropped.
fn item_dot(todo: &TodoView) -> StatusDot {
    if todo.waits_on_user() || todo.blocked_by.is_some() {
        StatusDot::Waiting
    } else if todo.is_done() {
        StatusDot::Ok
    } else {
        match todo.state {
            TodoState::Pending => StatusDot::Waiting,
            TodoState::InProgress => StatusDot::Busy,
            TodoState::Cancelled | TodoState::Completed | TodoState::Closed => StatusDot::Off,
        }
    }
}

/// What an item's second row says: the agent it was given to and how that
/// agent is doing, `FEN6 · working 4m`, or how the item ended,
/// `FEN6 · done` or `FEN6 · closed`; for an item given to no agent, its
/// state alone.
fn detail(todo: &TodoView, agent: Option<&TodoAgent>) -> String {
    if let Some(wait) = todo.user_wait_label() {
        return match agent {
            Some(agent) => format!("{} · {wait}", agent.label),
            None => wait.to_string(),
        };
    }
    if let Some(reason) = &todo.blocked_by {
        return match agent {
            Some(agent) => format!("{} · Blocked by {reason}", agent.label),
            None => format!("Blocked by {reason}"),
        };
    }
    let Some(agent) = agent else {
        return state_name(todo).to_string();
    };
    let status = if todo.is_done() {
        "done".to_string()
    } else if todo.state == TodoState::Cancelled {
        "cancelled".to_string()
    } else if todo.state.is_closed() {
        "closed".to_string()
    } else {
        agent_status(agent, todo.state)
    };
    if status.is_empty() {
        agent.label.clone()
    } else {
        format!("{} · {status}", agent.label)
    }
}

/// An item's state, said on its own row: `Ready to start` for a pending
/// one nothing holds back ([`TodoView::ready`]), `Done` only when proved,
/// `Cancelled` when dropped on purpose, `Closed` for any other finished
/// item.
fn state_name(todo: &TodoView) -> &'static str {
    match todo.state {
        TodoState::Pending if todo.ready => "Ready to start",
        TodoState::Pending => "Pending",
        TodoState::InProgress => "In progress",
        TodoState::Completed if todo.is_done() => "Done",
        TodoState::Cancelled => "Cancelled",
        TodoState::Completed | TodoState::Closed => "Closed",
    }
}

/// What an agent's row says after its code: `working 4m`, `idle`, or
/// only the time for an agent not listed here.
fn agent_status(agent: &TodoAgent, state: TodoState) -> String {
    let time = agent
        .running_for
        .filter(|_| state == TodoState::InProgress)
        .map(short_duration);
    let doing = agent
        .working
        .map(|working| if working { "working" } else { "idle" });
    match (doing, time) {
        (Some(doing), Some(time)) => format!("{doing} {time}"),
        (Some(doing), None) => doing.to_string(),
        (None, Some(time)) => time,
        (None, None) => String::new(),
    }
}

/// `12s`, `4m` or `1h 5m`.
pub(super) fn short_duration(elapsed: Duration) -> String {
    let secs = elapsed.as_secs();
    match secs {
        0..=59 => format!("{secs}s"),
        60..=3_599 => format!("{}m", secs / 60),
        _ => format!("{}h {}m", secs / 3_600, secs % 3_600 / 60),
    }
}
