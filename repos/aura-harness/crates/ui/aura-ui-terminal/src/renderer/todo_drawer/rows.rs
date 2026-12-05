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
//! A pending item no other item holds back, in a list that orders its
//! items, says `Ready to start`: it could run beside the work under way.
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

mod fit;
mod item;
mod merge;
mod pick;

use crate::app::merge_is_open;
use crate::components::{
    as_content, cell_style, content_text, list_row_with_detail, CellState, IconView, StatusIcon,
};
use crate::events::{MergeEntryView, MergeStateView, TodoProof, TodoState, TodoView};
use crate::{App, Theme};
#[cfg(test)]
use fit::fit;
pub(super) use fit::{fit_drawer, Fitted, Measure};
use item::item_lines;
use item::item_text;
use ratatui::style::Style;
use ratatui::text::{Line, Span};

/// The drawer's cap once more were loaded is that of every list drawer.
pub(super) use super::super::list_drawer::MAX_LOADED_ROWS;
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
}

impl Entry<'_> {
    /// Rows the entry takes on screen with `columns` for its text: an
    /// item its text's rows, wrapped, then its detail.
    pub(super) fn rows(self, columns: usize) -> usize {
        match self {
            Self::Open(todo) | Self::Closed(todo) => item_text(todo, columns).len() + 1,
            Self::Merge(entry) => merge::merge_text(entry, columns).len() + 1,
            Self::History { gap, .. } => 1 + usize::from(gap),
        }
    }
}

/// Every entry the drawer has for `app`'s list, before it is fitted to
/// the screen: the items still open with the merges still open, then the
/// history row when an item is closed or a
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
            let at = (room, app.host_icons());
            item_lines(todo, app.todo_agent(todo).as_ref(), at, theme)
        }
        Entry::Merge(entry) => {
            let live = app.open_channel_queue().and_then(|q| q.live_of(&entry.id));
            let now = chrono::Utc::now().timestamp();
            let marker = (Some(app.spinner_char()), app.host_icons());
            merge::merge_lines(entry, live, (room, now), marker, theme)
        }
        Entry::History { open, gap } => {
            let mut lines = vec![Line::default(); usize::from(gap)];
            lines.push(history_line(app, open, room, theme));
            lines
        }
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
    let hovered = CellState::of(false, app.todo_history_hovered());
    let cell = cell_style(theme, hovered, content_text(theme));
    list_row_with_detail(room, 0, icon, (HISTORY, count.as_deref()), cell, None)
}

#[cfg(test)]
mod tests;
