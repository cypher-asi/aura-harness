//! The lines the to-do drawer draws: its count, each item with its
//! marker and detail, and the "Finished to-dos" row.

use super::super::super::hud::truncate;
use super::super::super::plans::{marker, marker_color};
use super::super::super::side_list::{name_style, Tone};
use super::super::super::tasks::CLOSED_MARK;
use super::super::super::text::display_width;
use super::*;
use crate::app::TodoAgent;
use crate::components::{list_secondary, wrap_title, MAX_NAME_ROWS};
use crate::events::{PlanView, TodoState, TodoView};
use crate::{App, Theme};
use ratatui::style::Style;
use ratatui::text::{Line, Span};
use std::time::Duration;

/// `2 active · 1 done · 3 closed · 1 dropped`, with `Working on` before it
/// during a turn: `done` counts the items proved done, `dropped` those
/// cancelled on purpose, `closed` the other finished ones, each when there
/// are any.
pub(in crate::renderer::todo_drawer) fn count_spans(
    app: &App,
    theme: &Theme,
    working: bool,
    frame: Option<usize>,
) -> Vec<Span<'static>> {
    let todos = &app.hud().todos;
    let active = todos.iter().filter(|t| !t.state.is_closed()).count();
    let done = todos.iter().filter(|t| t.is_done()).count();
    let dropped = todos
        .iter()
        .filter(|t| t.state == TodoState::Cancelled)
        .count();
    let closed = todos
        .iter()
        .filter(|t| t.state.is_closed() && !t.is_done())
        .count()
        - dropped;
    let lit = Style::default().fg(theme.colors.list_primary);
    let mut spans = vec![Span::styled("⬢ ", Style::default().fg(theme.colors.faint))];
    let count = format!("{active} active");
    if working {
        match frame {
            Some(frame) => spans.extend(crate::animation::shimmer_spans(
                "Working",
                frame,
                Style::default(),
                (theme.colors.muted, theme.colors.foreground),
            )),
            None => spans.push(Span::styled("Working", lit)),
        }
        spans.push(Span::styled(
            format!(" on {count}"),
            Style::default().fg(theme.colors.muted),
        ));
    } else {
        spans.push(Span::styled(count, lit));
    }
    let muted = Style::default().fg(theme.colors.muted);
    if done > 0 {
        spans.push(Span::styled(format!(" · {done} done"), muted));
    }
    if closed > 0 {
        spans.push(Span::styled(format!(" · {closed} closed"), muted));
    }
    if dropped > 0 {
        spans.push(Span::styled(format!(" · {dropped} dropped"), muted));
    }
    spans
}

/// The rows of `entry`, each at most `room` columns wide.
pub(in crate::renderer::todo_drawer) fn entry_lines(
    app: &App,
    entry: Entry<'_>,
    room: usize,
    theme: &Theme,
) -> Vec<Line<'static>> {
    match entry {
        Entry::Open(todo) | Entry::Closed(todo) => {
            item_lines(todo, app.todo_agent(todo).as_ref(), room, theme)
        }
        Entry::History { open, gap } => {
            let mut lines = vec![Line::default(); usize::from(gap)];
            lines.push(history_line(app, open, theme));
            lines
        }
        Entry::Plan(plan) => super::plan_row::plan_lines(plan, room, theme).into(),
    }
}

/// An item's rows, each at most `room` columns wide: `◐ Fix the
/// redirect`, its text wrapped under itself, then under its text and in
/// the second tier, [`detail`]: `FEN6 · working 4m`.
pub(in crate::renderer::todo_drawer) fn item_lines(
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
pub(super) fn item_mark(todo: &TodoView) -> &'static str {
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
pub(super) fn item_marker(todo: &TodoView, theme: &Theme) -> (&'static str, ratatui::style::Color) {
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
pub(super) fn detail(todo: &TodoView, agent: Option<&TodoAgent>) -> String {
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
pub(super) fn state_name(todo: &TodoView) -> &'static str {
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
pub(super) fn agent_status(agent: &TodoAgent, state: TodoState) -> String {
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
pub(in crate::renderer::todo_drawer) fn short_duration(elapsed: Duration) -> String {
    let secs = elapsed.as_secs();
    match secs {
        0..=59 => format!("{secs}s"),
        60..=3_599 => format!("{}m", secs / 60),
        _ => format!("{}h {}m", secs / 3_600, secs % 3_600 / 60),
    }
}

/// `▸ Finished to-dos  5` folded, `▾ Finished to-dos` `open`, in `muted`.
pub(super) fn history_line(app: &App, open: bool, theme: &Theme) -> Line<'static> {
    let closed = app
        .hud()
        .todos
        .iter()
        .filter(|t| t.state.is_closed())
        .count();
    let muted = Style::default().fg(theme.colors.muted);
    let (arrow, count) = if open {
        ("▾", String::new())
    } else {
        ("▸", format!("  {closed}"))
    };
    Line::from(vec![
        Span::styled(format!("{arrow} "), muted),
        Span::styled(HISTORY, muted),
        Span::styled(count, Style::default().fg(theme.colors.faint)),
    ])
}
