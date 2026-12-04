//! The rows of the to-do drawer: its count, the items still open with the
//! agent on each, the "Finished to-dos" row a blank row under them and,
//! opened, the closed items.
//!
//! An item is its marker and its text, wrapped over as many rows as it
//! takes (up to [`MAX_NAME_ROWS`]) in the list's first tier, then, under
//! the text and in the second tier, the agent it was given to and how
//! that agent is doing, else the item's state, as a member is on the side
//! panel's MEMBERS.
//!
//! ```text
//! ▾  2 active · 1 done · 3 closed · 1 dropped
//! ◐  Fix the redirect
//!    FEN6 · working 4m
//! ●  Run the tests
//!    Pending
//!
//! ▸  Finished to-dos  5
//! ```
//!
//! A finished item is done only with evidence: its agent's ok report,
//! naming the code it shipped to the merge queue or saying it needed
//! none, a landed queue entry, or its coordinator marking it completed in
//! a turn that ended well (`●` in `success`, `done`). The merge of shipped
//! code is the queue's; a real failure of it reopens the item. One dropped on purpose stays `○` and `cancelled`. Any other is
//! only closed: no longer tracked and not claimed done (`○` and `closed`,
//! both muted).
//!
//! Nothing is bold. As on the side panel, only the marker has the item's
//! state color. The detail row is cut to the drawer.
//!
//! [`MAX_NAME_ROWS`]: crate::components::MAX_NAME_ROWS

mod item;
mod merge;

use crate::app::merge_is_open;
use crate::components::{
    as_content, cell_style, content_text, list_row_with_detail, CellState, IconView, StatusIcon,
};
use crate::events::{MergeEntryView, MergeStateView, TodoProof, TodoState, TodoView};
use crate::{App, Theme};
use item::item_lines;
use item::item_text;
use ratatui::style::Style;
use ratatui::text::{Line, Span};

/// The drawer's `Show less` row and its cap once more were loaded are
/// those of every list drawer (`SHOW_LESS` too).
pub(super) use super::super::list_drawer::{show_less_line, MAX_LOADED_ROWS};
/// What the history row is called.
pub(super) const HISTORY: &str = "Finished to-dos";

/// One entry of the drawer under its header: an item, on its rows,
/// or the history row.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Entry<'a> {
    /// An item still open
    Open(&'a TodoView),
    /// The history row, whether it is open, and whether a blank row sets
    /// it apart from the items above it
    History { open: bool, gap: bool },
    /// A closed item, under the opened history row
    Closed(&'a TodoView),
    /// A merge of the channel's queue, the merge runner's own work: with
    /// the items while it waits or runs, under the history once it ended
    Merge(&'a MergeEntryView),
    /// `Show less`, after the open items loaded past the first view: a
    /// click on it goes back to that view
    ShowLess,
}

impl Entry<'_> {
    /// Rows the entry takes on screen with `columns` for its text: an
    /// item its text's rows, wrapped, then its detail.
    pub(super) fn rows(self, columns: usize) -> usize {
        match self {
            Self::Open(todo) | Self::Closed(todo) => item_text(todo, columns).len() + 1,
            Self::Merge(entry) => merge::merge_text(entry, columns).len() + 1,
            Self::History { gap, .. } => 1 + usize::from(gap),
            Self::ShowLess => 1,
        }
    }
}

/// Every entry the drawer has for `app`'s list, before it is fitted to
/// the screen: the items still open with the merges still open, `Show
/// less` after them once more were loaded (not while maximized, which
/// loads them itself), then the history row when an item is closed or a
/// merge ended, a blank row under anything above it, then the closed
/// items and ended merges when the history is open (always, for a list
/// with nothing left open). A merge follows the item shipped with its
/// branch, else the items of its part.
pub(super) fn entries(app: &App) -> Vec<Entry<'_>> {
    let todos = &app.hud().todos;
    let mut rows: Vec<Entry<'_>> = todos
        .iter()
        .filter(|todo| !todo.state.is_closed())
        .map(Entry::Open)
        .collect();
    // Those past the pages loaded are counted in the header instead.
    if let Some(loaded) = app.todo_loaded() {
        rows.truncate(loaded);
    }
    let (open_merges, ended): (Vec<_>, Vec<_>) = app
        .todo_merges()
        .into_iter()
        .partition(|entry| merge_is_open(entry));
    place_merges(&mut rows, open_merges);
    if app.todo_loaded().is_some() && !app.todo_drawer_maximized() {
        rows.push(Entry::ShowLess);
    }
    let mut closed: Vec<Entry<'_>> = todos
        .iter()
        .filter(|t| t.state.is_closed())
        .map(Entry::Closed)
        .collect();
    place_merges(&mut closed, ended);
    // A finished list `/todos` brought back has only its history to show.
    let open = app.todo_history_open() || rows.is_empty();
    if !closed.is_empty() {
        rows.push(Entry::History {
            open,
            gap: !rows.is_empty(),
        });
        if open {
            rows.extend(closed);
        }
    }
    rows
}

/// Put each of `merges` in `rows` after the item shipped with its branch
/// (and the merges already after it), else at the end.
fn place_merges<'a>(rows: &mut Vec<Entry<'a>>, merges: Vec<&'a MergeEntryView>) {
    for merge in merges {
        let item = rows.iter().rposition(|entry| match entry {
            Entry::Open(todo) | Entry::Closed(todo) => todo
                .proof
                .as_ref()
                .is_some_and(|proof| shipped_with(proof, merge)),
            _ => false,
        });
        let mut at = item.map_or(rows.len(), |item| item + 1);
        while matches!(rows.get(at), Some(Entry::Merge(_))) {
            at += 1;
        }
        rows.insert(at, Entry::Merge(merge));
    }
}

/// Whether `proof` is of the item `merge` lands: shipped with its branch,
/// or landed as its merge commit.
fn shipped_with(proof: &TodoProof, merge: &MergeEntryView) -> bool {
    if proof.names(&merge.branch) {
        return true;
    }
    let landed = merge
        .merged
        .as_deref()
        .map(str::trim)
        .filter(|sha| !sha.is_empty());
    matches!((proof, landed), (TodoProof::Landed { merge: full }, Some(sha)) if full.starts_with(sha))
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

/// What the drawer shows of `entries` in at most `room` rows, with
/// `columns` for their text. With more to-dos loaded
/// ([`App::todo_loaded`]) it is a window of at most [`MAX_LOADED_ROWS`]
/// from where it was scrolled; else the default view ([`fit`]) in
/// [`MAX_TODO_ROWS`]. Either way the items left out are counted for the
/// header's `+N more`, not given a row.
///
/// [`MAX_TODO_ROWS`]: super::super::hud::MAX_TODO_ROWS
pub(super) fn fit_drawer(
    app: &App,
    entries: &[Entry<'_>],
    (room, columns): (usize, usize),
) -> Fitted {
    if let Some(loaded) = app.todo_loaded() {
        return fit_loaded(app, entries, (room, columns), loaded);
    }
    let start = history_start(app, entries);
    let room = room.min(super::super::hud::MAX_TODO_ROWS);
    let (shown, more) = fit(entries, room, start, columns);
    let scrolls = start.is_some() && more;
    let rows = if scrolls {
        room
    } else {
        rows_of(entries, &shown, columns)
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
fn fit_loaded(
    app: &App,
    entries: &[Entry<'_>],
    (room, columns): (usize, usize),
    loaded: usize,
) -> Fitted {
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
    let total = rows_of(entries, &all, columns);
    if total <= room {
        return Fitted {
            shown: all,
            hidden,
            scrolls: false,
            rows: total,
        };
    }
    Fitted {
        shown: scrolled(entries, app.todo_history_scroll(), (room, columns)),
        hidden,
        scrolls: true,
        rows: room,
    }
}

/// Rows the entries `shown` of `entries` take with `columns` for text.
pub(super) fn rows_of(entries: &[Entry<'_>], shown: &[usize], columns: usize) -> usize {
    shown.iter().map(|&at| entries[at].rows(columns)).sum()
}

/// Which of `entries` fit in `room` rows, and whether some are left out
/// (the header counts them). With the history open the entries start at
/// `start`, where the wheel left them, moved up so the last page is full.
/// Otherwise they start at the item in progress, so it stays in view,
/// and keep the history row; the item in progress shows even in fewer
/// rows than it takes, cut short.
pub(super) fn fit(
    entries: &[Entry<'_>],
    room: usize,
    start: Option<usize>,
    columns: usize,
) -> (Vec<usize>, bool) {
    let all: Vec<usize> = (0..entries.len()).collect();
    if rows_of(entries, &all, columns) <= room {
        return (all, false);
    }
    if let Some(start) = start {
        return (scrolled(entries, start, (room, columns)), true);
    }
    let current = entries
        .iter()
        .position(|e| matches!(e, Entry::Open(t) if t.state == TodoState::InProgress))
        .unwrap_or(0);
    let (first, end) = window(entries, current, (room, columns));
    if first == end {
        return (vec![current], true);
    }
    let mut shown: Vec<usize> = (first..end).collect();
    let history = entries
        .iter()
        .position(|e| matches!(e, Entry::History { .. }));
    if let Some(history) = history.filter(|&at| at >= end) {
        // The last items give their rows to the history row.
        let needs = entries[history].rows(columns);
        while shown.len() > 1 && rows_of(entries, &shown, columns) + needs > room {
            shown.pop();
        }
        if rows_of(entries, &shown, columns) + needs <= room {
            shown.push(history);
        }
    }
    (shown, true)
}

/// The entries that fill `room` rows from `start` on, `start` moved up so
/// the window reaches the last entry when it can; at least one entry.
fn scrolled(entries: &[Entry<'_>], start: usize, (room, columns): (usize, usize)) -> Vec<usize> {
    let rows = |at: usize| entries[at].rows(columns);
    let (mut last_page, mut used) = (entries.len(), 0);
    while last_page > 0 && used + rows(last_page - 1) <= room {
        last_page -= 1;
        used += rows(last_page);
    }
    let start = start.min(last_page).min(entries.len().saturating_sub(1));
    let (mut end, mut used) = (start, 0);
    while end < entries.len() && used + rows(end) <= room {
        used += rows(end);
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
        .iter()
        .any(|e| matches!(e, Entry::History { open: true, .. }))
        .then(|| app.todo_history_scroll())
}

/// The entries that fill `room` rows from `current` on, then before it
/// once the list ends, as the range `first..end`; empty when `current`
/// alone takes more.
fn window(
    entries: &[Entry<'_>],
    current: usize,
    (room, columns): (usize, usize),
) -> (usize, usize) {
    let rows = |at: usize| entries[at].rows(columns);
    let (mut first, mut end, mut used) = (current, current, 0);
    while end < entries.len() && used + rows(end) <= room {
        used += rows(end);
        end += 1;
    }
    while end > current && first > 0 && used + rows(first - 1) <= room {
        first -= 1;
        used += rows(first);
    }
    (first, end)
}

/// `2 active · 1 done · 3 closed · 1 dropped`, with `Working on` before it
/// during a turn: `active` counts the items and merges still open, `done`
/// the items proved done and the merges landed, `dropped` the items
/// cancelled on purpose, `closed` the other finished ones and the merges
/// that failed, each when there are any.
pub(super) fn count_spans(
    app: &App,
    theme: &Theme,
    working: bool,
    frame: Option<usize>,
) -> Vec<Span<'static>> {
    let todos = &app.hud().todos;
    let merges = app.todo_merges();
    let open_merges = merges.iter().filter(|entry| merge_is_open(entry)).count();
    let landed_merges = merges
        .iter()
        .filter(|entry| entry.state == MergeStateView::Merged)
        .count();
    let active = todos.iter().filter(|t| !t.state.is_closed()).count() + open_merges;
    let done = todos.iter().filter(|t| t.is_done()).count() + landed_merges;
    let dropped = todos
        .iter()
        .filter(|t| t.state == TodoState::Cancelled)
        .count();
    let closed = todos
        .iter()
        .filter(|t| t.state.is_closed() && !t.is_done())
        .count()
        - dropped
        + (merges.len() - open_merges - landed_merges);
    let lit = content_text(theme);
    let mut spans = Vec::new();
    let count = format!("{active} active");
    if working {
        match frame {
            Some(frame) => spans.extend(crate::animation::shimmer_spans(
                "Working",
                frame,
                lit,
                (theme.colors.muted, theme.colors.foreground),
            )),
            None => spans.push(Span::styled("Working", lit)),
        }
        spans.push(Span::styled(
            format!(" on {count}"),
            as_content(theme, Style::default().fg(theme.colors.muted)),
        ));
    } else {
        spans.push(Span::styled(count, lit));
    }
    let muted = as_content(theme, Style::default().fg(theme.colors.muted));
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
            item_lines(todo, app.todo_agent(todo).as_ref(), room, theme)
        }
        Entry::Merge(entry) => {
            let live = app.open_channel_queue().and_then(|q| q.live_of(&entry.id));
            let now = chrono::Utc::now().timestamp();
            let spinner = Some(app.spinner_char());
            merge::merge_lines(entry, live, (room, now), spinner, theme)
        }
        Entry::History { open, gap } => {
            let mut lines = vec![Line::default(); usize::from(gap)];
            lines.push(history_line(app, open, room, theme));
            lines
        }
        Entry::ShowLess => vec![show_less_line(app.todo_less_hovered(), theme)],
    }
}

/// `▸  Finished to-dos  5` folded, `▾  Finished to-dos` open. The chevron
/// is the row's icon; the words are the list's first tier. The count,
/// while folded, follows the name.
fn history_line(app: &App, open: bool, room: usize, theme: &Theme) -> Line<'static> {
    let ended = app.todo_merges().into_iter().filter(|m| !merge_is_open(m));
    let closed = app
        .hud()
        .todos
        .iter()
        .filter(|t| t.state.is_closed())
        .count()
        + ended.count();
    let chevron = IconView::chevron(open, theme.colors.muted).text(app.host_icons());
    let icon = StatusIcon::new(&chevron, theme.colors.muted);
    let count = (!open).then(|| closed.to_string());
    let cell = cell_style(theme, CellState::Normal, content_text(theme));
    list_row_with_detail(room, 0, icon, (HISTORY, count.as_deref()), cell, None)
}

#[cfg(test)]
mod tests;
