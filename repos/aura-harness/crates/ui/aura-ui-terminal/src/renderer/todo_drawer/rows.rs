//! The rows of the to-do drawer: its count, the items still open with the
//! agent on each, the "Finished to-dos" row and, opened, the closed items.
//!
//! An item takes two rows, as a member does on the side panel's MEMBERS:
//! its marker and its text, then, under the text and in gray, the agent
//! it was given to and how that agent is doing, else the item's state.
//!
//! ```text
//! ⬢ 2 active · 1 done · 3 closed · 1 dropped
//! ◐ Fix the redirect
//!   FEN6 · working 4m
//! ☐ Run the tests
//!   Pending
//! ▸ Finished to-dos  5
//! ```
//!
//! A finished item is done only with evidence: a landed queue entry, its
//! agent's ok report of work that needed no code, or its coordinator
//! marking it completed in a turn that ended well (`✓` in `success`,
//! `done`). One dropped on purpose stays `⊘` and `cancelled`. Any other is
//! only closed: no longer tracked and not claimed done (`–` and `closed`,
//! both muted).
//!
//! Nothing is bold. As on the side panel, only the marker has the item's
//! state color: the text is `foreground` while the item is open and
//! `muted` once it is closed. Each row is cut to the drawer on its own.

use super::super::hud::truncate;
use super::super::plans::{marker, marker_color};
use super::super::side_list::{name_style, Tone};
use super::super::tasks::CLOSED_MARK;
use super::super::text::display_width;
use crate::app::TodoAgent;
use crate::events::{PlanView, TodoState, TodoView};
use crate::{App, Theme};
use ratatui::style::Style;
use ratatui::text::{Line, Span};
use std::time::Duration;

/// Rows an item takes: its text, then its agent and status.
const ITEM_ROWS: usize = 2;
/// Most rows the drawer takes once more to-dos were loaded than its
/// default view shows: ten of them, so the chat stays usable.
pub(super) const MAX_LOADED_ROWS: usize = 20;
/// What the history row is called.
pub(super) const HISTORY: &str = "Finished to-dos";

/// One entry of the drawer under its header: an item, on its two rows,
/// or the history row.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Entry<'a> {
    /// The plan the agent works to, above its items: a click opens it
    Plan(&'a PlanView),
    /// An item still open
    Open(&'a TodoView),
    /// The history row, and whether it is open
    History(bool),
    /// A closed item, under the opened history row
    Closed(&'a TodoView),
}

impl Entry<'_> {
    /// Rows the entry takes on screen.
    pub(super) const fn rows(self) -> usize {
        match self {
            Self::Plan(_) | Self::Open(_) | Self::Closed(_) => ITEM_ROWS,
            Self::History(_) => 1,
        }
    }
}

/// Every entry the drawer has for `app`'s list, before it is fitted to
/// the screen: the items still open, then the history row when an item is
/// closed, then the closed items when the history is open (always, for a
/// list with nothing left open).
pub(super) fn entries(app: &App) -> Vec<Entry<'_>> {
    let todos = &app.hud().todos;
    let mut rows: Vec<Entry<'_>> = todos
        .iter()
        .filter(|todo| !todo.state.is_closed())
        .map(Entry::Open)
        .collect();
    let plan = app.active_plan().filter(|plan| !plan.name.is_empty());
    // Those past the pages loaded are counted in the header instead.
    if let Some(loaded) = app.todo_loaded() {
        rows.truncate(loaded);
    }
    let closed: Vec<&TodoView> = todos.iter().filter(|t| t.state.is_closed()).collect();
    // A finished list `/todos` brought back has only its history to show.
    let open = app.todo_history_open() || rows.is_empty();
    if !closed.is_empty() {
        rows.push(Entry::History(open));
        if open {
            rows.extend(closed.into_iter().map(Entry::Closed));
        }
    }
    // The plan heads its items, whichever of them are shown.
    if let Some(plan) = plan {
        rows.insert(0, Entry::Plan(plan));
    }
    rows
}

/// Which entries the drawer shows in at most `room` rows, and how.
pub(super) struct Fitted {
    /// The entries on screen, by index
    pub(super) shown: Vec<usize>,
    /// Open items left out, which the header's `+N more` counts
    pub(super) hidden: usize,
    /// Whether they are a window the wheel and `Alt+PgUp`/`PgDn` scroll
    pub(super) scrolls: bool,
    /// Rows the drawer takes for them: all of `room` while they scroll,
    /// so scrolling never changes its height, however many rows the
    /// entries in view take
    pub(super) rows: usize,
}

/// What the drawer shows of `entries` in at most `room` rows. With more
/// to-dos loaded ([`App::todo_loaded`]) it is a window of at most
/// [`MAX_LOADED_ROWS`] from where it was scrolled; else the default view
/// ([`fit`]) in [`MAX_TODO_ROWS`]. Either way the items left out are
/// counted for the header's `+N more`, not given a row.
///
/// [`MAX_TODO_ROWS`]: super::super::hud::MAX_TODO_ROWS
pub(super) fn fit_drawer(app: &App, entries: &[Entry<'_>], room: usize) -> Fitted {
    if let Some(loaded) = app.todo_loaded() {
        return fit_loaded(app, entries, room, loaded);
    }
    let start = history_start(app, entries);
    let room = room.min(super::super::hud::MAX_TODO_ROWS);
    let (shown, more) = fit(entries, room, start);
    let scrolls = start.is_some() && more;
    let rows = if scrolls {
        room
    } else {
        rows_of(entries, &shown)
    };
    // An opened history scrolls; else the open items left out are counted.
    let hidden = if scrolls {
        0
    } else {
        (0..entries.len())
            .filter(|at| matches!(entries[*at], Entry::Open(_)) && !shown.contains(at))
            .count()
    };
    Fitted {
        shown,
        hidden,
        scrolls,
        rows,
    }
}

/// [`fit_drawer`] once `loaded` open items were loaded: all of them in
/// `room` (at most [`MAX_LOADED_ROWS`] unless maximized), else a window
/// from where the wheel left it.
fn fit_loaded(app: &App, entries: &[Entry<'_>], room: usize, loaded: usize) -> Fitted {
    let open = app
        .hud()
        .todos
        .iter()
        .filter(|t| !t.state.is_closed())
        .count();
    let hidden = open.saturating_sub(loaded);
    // Maximized, the drawer takes the rows the chat panel leaves it.
    let room = if app.todo_drawer_maximized() {
        room
    } else {
        room.min(MAX_LOADED_ROWS)
    };
    let all: Vec<usize> = (0..entries.len()).collect();
    let total = rows_of(entries, &all);
    if total <= room {
        return Fitted {
            shown: all,
            hidden,
            scrolls: false,
            rows: total,
        };
    }
    Fitted {
        shown: scrolled(entries, app.todo_history_scroll(), room),
        hidden,
        scrolls: true,
        rows: room,
    }
}

/// Rows the entries `shown` of `entries` take.
pub(super) fn rows_of(entries: &[Entry<'_>], shown: &[usize]) -> usize {
    shown.iter().map(|&at| entries[at].rows()).sum()
}

/// Which of `entries` fit in `room` rows, and whether some are left out
/// (the header counts them). With the history open the entries start at
/// `start`, where the wheel left them, moved up so the last page is full.
/// Otherwise they start at the item in progress, so it stays in view,
/// and keep the history row; the item in progress shows even in fewer
/// rows than it takes, cut short.
pub(super) fn fit(entries: &[Entry<'_>], room: usize, start: Option<usize>) -> (Vec<usize>, bool) {
    let all: Vec<usize> = (0..entries.len()).collect();
    if rows_of(entries, &all) <= room {
        return (all, false);
    }
    if let Some(start) = start {
        return (scrolled(entries, start, room), true);
    }
    let current = entries
        .iter()
        .position(|e| matches!(e, Entry::Open(t) if t.state == TodoState::InProgress))
        .unwrap_or(0);
    let (first, end) = window(entries, current, room);
    if first == end {
        return (vec![current], true);
    }
    let mut shown: Vec<usize> = (first..end).collect();
    let history = entries.iter().position(|e| matches!(e, Entry::History(_)));
    if let Some(history) = history.filter(|&at| at >= end) {
        // The last items give their rows to the history row.
        while shown.len() > 1 && rows_of(entries, &shown) >= room {
            shown.pop();
        }
        if rows_of(entries, &shown) < room {
            shown.push(history);
        }
    }
    (shown, true)
}

/// The entries that fill `room` rows from `start` on, `start` moved up so
/// the window reaches the last entry when it can; at least one entry.
fn scrolled(entries: &[Entry<'_>], start: usize, room: usize) -> Vec<usize> {
    let (mut last_page, mut used) = (entries.len(), 0);
    while last_page > 0 && used + entries[last_page - 1].rows() <= room {
        last_page -= 1;
        used += entries[last_page].rows();
    }
    let start = start.min(last_page).min(entries.len().saturating_sub(1));
    let (mut end, mut used) = (start, 0);
    while end < entries.len() && used + entries[end].rows() <= room {
        used += entries[end].rows();
        end += 1;
    }
    if end == start {
        return vec![start];
    }
    (start..end).collect()
}

/// Where the drawer starts its entries while the history is open: the
/// entry the wheel left first. `None` while the history is folded.
pub(super) fn history_start(app: &App, entries: &[Entry<'_>]) -> Option<usize> {
    entries
        .contains(&Entry::History(true))
        .then(|| app.todo_history_scroll())
}

/// The entries that fill `room` rows from `current` on, then before it
/// once the list ends, as the range `first..end`; empty when `current`
/// alone takes more.
fn window(entries: &[Entry<'_>], current: usize, room: usize) -> (usize, usize) {
    let (mut first, mut end, mut used) = (current, current, 0);
    while end < entries.len() && used + entries[end].rows() <= room {
        used += entries[end].rows();
        end += 1;
    }
    while end > current && first > 0 && used + entries[first - 1].rows() <= room {
        first -= 1;
        used += entries[first].rows();
    }
    (first, end)
}

/// `2 active · 1 done · 3 closed · 1 dropped`, with `Working on` before it
/// during a turn: `done` counts the items proved done, `dropped` those
/// cancelled on purpose, `closed` the other finished ones, each when there
/// are any.
pub(super) fn count_spans(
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
    let lit = Style::default().fg(theme.colors.foreground);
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
            Style::default().fg(theme.colors.secondary),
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
pub(super) fn entry_lines(
    app: &App,
    entry: Entry<'_>,
    room: usize,
    theme: &Theme,
) -> Vec<Line<'static>> {
    match entry {
        Entry::Open(todo) | Entry::Closed(todo) => {
            item_lines(todo, app.todo_agent(todo).as_ref(), room, theme).into()
        }
        Entry::History(open) => vec![history_line(app, open, theme)],
        Entry::Plan(plan) => super::plan_row::plan_lines(plan, room, theme).into(),
    }
}

/// An item's two rows: `◐ Fix the redirect`, then under its text and in
/// `muted`, [`detail`]: `FEN6 · working 4m`.
pub(super) fn item_lines(
    todo: &TodoView,
    agent: Option<&TodoAgent>,
    room: usize,
    theme: &Theme,
) -> [Line<'static>; ITEM_ROWS] {
    let (mark, color) = item_marker(todo, theme);
    let indent = display_width(mark) + 1;
    let text_room = room.saturating_sub(indent).max(1);
    let text = Line::from(vec![
        Span::styled(format!("{mark} "), Style::default().fg(color)),
        Span::styled(
            truncate(&todo.content.replace('\n', " "), text_room),
            name_style(Tone::active_if(!todo.state.is_closed()), theme),
        ),
    ]);
    let detail = Line::from(vec![
        Span::raw(" ".repeat(indent)),
        Span::styled(
            truncate(&detail(todo, agent), text_room),
            Style::default().fg(theme.colors.muted),
        ),
    ]);
    [text, detail]
}

/// An item's marker and its color: the state's while it is open or
/// dropped, then `✓` in `success` when done and a muted `–` when only
/// closed.
fn item_marker(todo: &TodoView, theme: &Theme) -> (&'static str, ratatui::style::Color) {
    if todo.is_done() {
        (marker(TodoState::Completed), theme.colors.success)
    } else if matches!(todo.state, TodoState::Completed | TodoState::Closed) {
        (CLOSED_MARK, theme.colors.muted)
    } else {
        (marker(todo.state), marker_color(todo.state, theme))
    }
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

/// `▸ Finished to-dos  5` folded, `▾ Finished to-dos` `open`, in `muted`.
fn history_line(app: &App, open: bool, theme: &Theme) -> Line<'static> {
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

#[cfg(test)]
mod tests;
