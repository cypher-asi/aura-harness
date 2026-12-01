//! One item of the to-do drawer on its rows: its marker and text,
//! wrapped, then the agent it was given to and how that agent is doing,
//! else the item's state.

use super::super::super::hud::truncate;
use super::super::super::plans::{marker, marker_color};
use super::super::super::side_list::{name_style, Tone};
use super::super::super::tasks::CLOSED_MARK;
use super::super::super::text::display_width;
use crate::app::TodoAgent;
use crate::components::{list_secondary, wrap_title, MAX_NAME_ROWS};
use crate::events::{TodoState, TodoView};
use crate::Theme;
use ratatui::style::Style;
use ratatui::text::{Line, Span};
use std::time::Duration;

/// An item's rows, each at most `room` columns wide: `◐ Fix the
/// redirect`, its text wrapped under itself, then under its text and in
/// the second tier, [`detail`]: `FEN6 · working 4m`.
pub(super) fn item_lines(
    todo: &TodoView,
    agent: Option<&TodoAgent>,
    room: usize,
    theme: &Theme,
) -> Vec<Line<'static>> {
    let (mark, color) = item_marker(todo, theme);
    let indent = display_width(mark) + 1;
    let text_room = room.saturating_sub(indent).max(1);
    let name = name_style(Tone::active_if(!todo.state.is_closed()), theme);
    let mut lines: Vec<Line<'static>> = item_text(todo, room)
        .into_iter()
        .enumerate()
        .map(|(at, text)| {
            let lead = if at == 0 {
                Span::styled(format!("{mark} "), Style::default().fg(color))
            } else {
                Span::raw(" ".repeat(indent))
            };
            Line::from(vec![lead, Span::styled(truncate(&text, text_room), name)])
        })
        .collect();
    lines.push(Line::from(vec![
        Span::raw(" ".repeat(indent)),
        Span::styled(
            truncate(&detail(todo, agent), text_room),
            list_secondary(theme),
        ),
    ]));
    lines
}

/// An item's text wrapped beside its marker, in `room` columns: at least
/// one row, at most [`MAX_NAME_ROWS`].
pub(super) fn item_text(todo: &TodoView, room: usize) -> Vec<String> {
    let indent = display_width(item_mark(todo)) + 1;
    wrap_title(&todo.content, room.saturating_sub(indent), MAX_NAME_ROWS)
}

/// An item's marker: the state's while it is open or dropped, `✓` when
/// done and `–` when only closed.
fn item_mark(todo: &TodoView) -> &'static str {
    if todo.is_done() {
        marker(TodoState::Completed)
    } else if matches!(todo.state, TodoState::Completed | TodoState::Closed) {
        CLOSED_MARK
    } else {
        marker(todo.state)
    }
}

/// An item's marker and its color: the state's while it is open or
/// dropped, `success` when done and `muted` when only closed.
fn item_marker(todo: &TodoView, theme: &Theme) -> (&'static str, ratatui::style::Color) {
    let color = if todo.is_done() {
        theme.colors.success
    } else if matches!(todo.state, TodoState::Completed | TodoState::Closed) {
        theme.colors.muted
    } else {
        marker_color(todo.state, theme)
    };
    (item_mark(todo), color)
}

/// What an item's second row says: the agent it was given to and how that
/// agent is doing, `FEN6 · working 4m`, or how the item ended,
/// `FEN6 · done` or `FEN6 · closed`; for an item given to no agent, its
/// state alone.
fn detail(todo: &TodoView, agent: Option<&TodoAgent>) -> String {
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

/// An item's state, said on its own row: `Done` only when proved,
/// `Cancelled` when dropped on purpose, `Closed` for any other finished
/// item.
fn state_name(todo: &TodoView) -> &'static str {
    match todo.state {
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
