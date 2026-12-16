//! The to-do drawer between the Chat body and the input.
//!
//! The drawer lists the to-do list of the agent on screen while it has
//! an item still open, during a turn and between turns. The list itself
//! is the agent's [`Hud::todos`](super::hud::Hud), which every
//! [`UiCommand::SetTodos`](crate::events::UiCommand) replaces; the drawer
//! only keeps how it is shown.
//!
//! Its state belongs to the drawer, not the agent: whether it is folded
//! to its header carries over turns and agents, and a new empty list
//! opens it again. A forced drawer shows a list with every item closed,
//! which otherwise hides it, until `/todos` puts it away or the list is
//! emptied. `/todos` forces a hidden list back, and otherwise folds or
//! opens the drawer.
//!
//! The drawer lists only the items still open. The closed ones (done and
//! cancelled) and the merges that ended sit under its "Finished to-dos"
//! row, folded by default: a click on that row, `Alt+H` or `/todos
//! history` opens or folds it, whichever of them it holds. An opened
//! history starts the drawer at its row, so what it holds shows however
//! many items and merges are still open.
//!
//! Whenever the drawer leaves entries out, the wheel over its rows and
//! `Alt+PgUp`/`PgDn` scroll them ([`scroll`]); elsewhere the wheel is the
//! chat's. The room its entries leave is filled with the next one, cut
//! short, rather than left blank.
//!
//! Past its first view, a left press on `+N more` (or `Alt+M`) loads the
//! next [`paging::TODO_PAGE`] items still open, for the agent on screen,
//! starting the window at the first entry the first view left out; the
//! drawer then scrolls them with the wheel and `Alt+PgUp`/`PgDn`, loading
//! the next page as the last one loaded comes into view. The header's
//! slot then reads `less`, in the same cell: a press on it (or `Alt+L`)
//! goes back to the first view, as do folding the drawer, another
//! agent's list or a list that fits the first view again.
//!
//! In a channel the drawer also lists the channel's merges, or the
//! member's in a member's chat ([`merges`]), each after the item shipped
//! with its branch, else after the items.
//!
//! Mouse: a left press on the header row folds or opens the drawer, one
//! on the history row its history. A press on the drawer's rows starts
//! selecting their text (`app::dock_selection`): dragged, the text is
//! copied when the button comes up, and held past the rows' top or bottom
//! it scrolls them, as the wheel does under it (`app::dock_scroll`); let go where it went down, on an item
//! it opens the agent it was given to (nothing for an item given to no
//! agent), on a merge the merge runner's panel at its run. The drawer has no
//! highlight, so no key opens an item and the wheel moves none. A pointer move over the header
//! lights its toggle and is never used up, so the rest of the screen
//! still sees where the pointer went.
//!
//! Each item still open shows the agent it was given to ([`TodoAgent`]):
//! its code, whether it works, and how long the item has been in
//! progress, timed from when this app first saw it so.

use super::App;
use crate::events::{TodoState, TodoView};
use crossterm::event::{MouseButton, MouseEventKind};
pub(crate) use merges::{merge_is_open, TodoHit};
#[cfg(test)]
pub(crate) use paging::TODO_PAGE;
use paging::{Drawn, Paging};
use ratatui::layout::Rect;
use std::collections::HashMap;
use std::time::{Duration, Instant};

/// The agent an item still open was given to, as its row shows it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct TodoAgent {
    /// Its code, else the name it was given by
    pub label: String,
    /// Whether it works right now; `None` for an agent not listed here
    pub working: Option<bool>,
    /// How long the item has been in progress, as seen here
    pub running_for: Option<Duration>,
}

/// State of the to-do drawer.
#[derive(Debug, Default)]
pub(crate) struct TodoDrawer {
    /// Whether only the header shows
    folded: bool,
    /// Whether the drawer shows a list with every item closed
    forced: bool,
    /// Where the header was drawn in the last frame
    header: Option<Rect>,
    /// Whether the pointer is over the header, off its other buttons,
    /// which lights its fold toggle
    hovered: bool,
    /// Whether the pointer is anywhere on the header's row, which fills
    /// it as a hovered heading
    header_hovered: bool,
    /// Whether the history of closed items is open
    history_open: bool,
    /// Where the history row was drawn in the last frame
    history_row: Option<Rect>,
    /// Whether the pointer is on the history row
    history_hovered: bool,
    /// First entry shown while the history is open or the drawer was
    /// scrolled: the history row when it opens, then wherever the wheel
    /// moves it
    history_scroll: usize,
    /// The agent whose list the wheel or `Alt+PgUp`/`PgDn` scrolled out
    /// of the picked default view: its drawer is then a window from
    /// `history_scroll` until it goes back to that view
    scrolled: Option<String>,
    /// Where the rows the wheel scrolls were drawn in the last frame;
    /// `None` while they all fit or the history is folded
    scroll_rows: Option<Rect>,
    /// Each item's and merge's rows in the last frame, with what a click
    /// on them opens
    item_hits: Vec<(Rect, TodoHit)>,
    /// Its rows inside its borders in the last frame, which a drag
    /// selects text in
    body: Option<Rect>,
    /// Where the header's `+N more` was drawn in the last frame
    more_row: Option<Rect>,
    /// Whether the pointer is on `+N more`
    more_hovered: bool,
    /// The item under the pointer, by its place among those drawn
    hovered_item: Option<usize>,
    /// Whether the drawer fills the chat panel while open
    maximized: bool,
    /// Rows the drawer took in the last frame, kept through a wheel
    /// gesture over it
    height: u16,
    /// Where the maximize button was drawn in the last frame
    maximize_cell: Option<Rect>,
    /// Whether the pointer is over the maximize button
    maximize_hovered: bool,
    /// The open to-dos loaded past the default view, if any
    paging: Option<Paging>,
    /// What the last frame showed
    drawn: Drawn,
    /// When each item was first seen in progress, by agent and text
    started: HashMap<(String, String), Instant>,
    /// When a merge under test the drawer drew reads differently
    merge_due: Option<Instant>,
}

impl App {
    /// Whether the to-do drawer shows only its header.
    #[must_use]
    pub(crate) const fn todo_drawer_folded(&self) -> bool {
        self.todo_drawer.folded
    }

    /// Whether the pointer is over the drawer's header, which lights its
    /// toggle.
    #[must_use]
    pub(crate) const fn todo_drawer_hovered(&self) -> bool {
        self.todo_drawer.hovered
    }

    /// Whether the pointer is anywhere on the drawer's header row, its
    /// buttons included, which fills the row as a hovered heading.
    #[must_use]
    pub(crate) const fn todo_header_hovered(&self) -> bool {
        self.todo_drawer.header_hovered
    }

    /// Whether the pointer is on the "Finished to-dos" row.
    #[must_use]
    pub(crate) const fn todo_history_hovered(&self) -> bool {
        self.todo_drawer.history_hovered
    }

    /// Whether the drawer has anything to show: an agent's list with an
    /// item still open, or any list while the drawer is forced. In a
    /// channel that is its coordinator's list; screens with no agent,
    /// CHANNELS with no channel open among them, have no to-dos.
    #[must_use]
    pub(crate) fn todo_drawer_shown(&self) -> bool {
        if self.no_agent_on_screen() {
            return false;
        }
        self.hud.has_open_todos()
            || (self.todo_drawer.forced && !self.hud.todos.is_empty())
            || self.has_open_merges()
    }

    /// Fold the drawer to its header, or open it, in its default view.
    pub(crate) fn toggle_todo_drawer(&mut self) {
        self.todo_drawer.folded = !self.todo_drawer.folded;
        self.reset_todo_paging();
    }

    /// Show the drawer open, even for a list with every item closed,
    /// which otherwise hides it.
    pub(super) fn show_todo_drawer(&mut self) {
        self.todo_drawer.forced = true;
        self.todo_drawer.folded = false;
    }

    /// Stop showing a list with every item closed, leaving the fold as
    /// it is.
    pub(super) fn unforce_todo_drawer(&mut self) {
        self.todo_drawer.forced = false;
    }

    /// What `/todos` does to the drawer: bring a hidden list back open,
    /// put a finished list that it brought back away again, and fold or
    /// open a list still in progress.
    pub(super) fn cycle_todo_drawer(&mut self) {
        if !self.todo_drawer_shown() {
            self.show_todo_drawer();
        } else if self.todo_drawer.forced && !self.hud.has_open_todos() {
            self.todo_drawer.forced = false;
        } else {
            self.toggle_todo_drawer();
        }
    }

    /// Record where the drawer drew its header this frame; `None` when it
    /// was not drawn, which also ends a hover over it.
    pub(crate) fn set_todo_drawer_header(&mut self, header: Option<Rect>) {
        self.todo_drawer.header = header;
        if header.is_none() {
            self.todo_drawer.hovered = false;
            self.todo_drawer.header_hovered = false;
        }
    }

    /// Pointer state that changes how the drawer looks, so a move that
    /// leaves it as it was skips a redraw: its lit buttons and rows, and
    /// the item lit under the pointer.
    pub(super) const fn todo_drawer_pointer_state(&self) -> ([bool; 5], Option<usize>) {
        let drawer = &self.todo_drawer;
        let lit = [
            drawer.hovered,
            drawer.header_hovered,
            drawer.history_hovered,
            drawer.maximize_hovered,
            drawer.more_hovered,
        ];
        (lit, drawer.hovered_item)
    }

    /// Forget the pointer over the drawer, as when the mouse went
    /// somewhere the drawer can't follow.
    pub(super) fn drop_todo_drawer_hover(&mut self) {
        self.todo_drawer.hovered = false;
        self.todo_drawer.header_hovered = false;
        self.todo_drawer.history_hovered = false;
        self.todo_drawer.more_hovered = false;
        self.todo_drawer.hovered_item = None;
        self.todo_drawer.maximize_hovered = false;
    }

    /// Open the drawer and stop forcing it, for a list that was emptied:
    /// the next list starts open, whatever the last one did.
    pub(super) fn reset_todo_drawer(&mut self) {
        self.todo_drawer.folded = false;
        self.todo_drawer.forced = false;
        self.reset_todo_paging();
    }

    /// Whether the history of closed items is open.
    #[must_use]
    pub(crate) const fn todo_history_open(&self) -> bool {
        self.todo_drawer.history_open
    }

    /// Open or fold the history of closed items and ended merges
    /// (`Alt+H`, `/todos history`, a click on its row). Returns whether
    /// there was one. An opened history starts at its own row, so what
    /// it holds shows at once.
    pub(crate) fn toggle_todo_history(&mut self) -> bool {
        if !self.has_todo_history() {
            return false;
        }
        self.todo_drawer.history_open = !self.todo_drawer.history_open;
        self.todo_drawer.scrolled = None;
        self.todo_drawer.history_scroll = if self.todo_drawer.history_open {
            self.todo_history_row_index()
        } else {
            0
        };
        true
    }

    /// Whether the drawer has a history row: a closed item or an ended
    /// merge to list under it, as the renderer draws it.
    fn has_todo_history(&self) -> bool {
        self.hud.todos.iter().any(|todo| todo.state.is_closed())
            || self.todo_merges().into_iter().any(|m| !merge_is_open(m))
    }

    /// Where the history row is among the drawer's entries: after the
    /// items still open (those loaded, once pages are) and the merges
    /// still open.
    pub(in crate::app) fn todo_history_row_index(&self) -> usize {
        let open = self
            .hud
            .todos
            .iter()
            .filter(|t| !t.state.is_closed())
            .count();
        let listed = self.todo_loaded().map_or(open, |loaded| open.min(loaded));
        listed
            + self
                .todo_merges()
                .into_iter()
                .filter(|m| merge_is_open(m))
                .count()
    }

    /// First entry the drawer shows while its history is open.
    #[must_use]
    pub(crate) const fn todo_history_scroll(&self) -> usize {
        self.todo_drawer.history_scroll
    }

    /// Record the rows the drawer took this frame.
    pub(crate) fn note_todo_drawer_height(&mut self, height: u16) {
        self.todo_drawer.height = height;
    }

    /// The rows the drawer keeps while a wheel gesture scrolls it: its
    /// last frame's, so neither a page loading nor the list changing moves
    /// its top edge under the pointer mid-gesture.
    #[must_use]
    pub(crate) fn todo_drawer_height_held(&self) -> Option<u16> {
        let height = self.todo_drawer.height;
        (height > 0 && self.wheel_gesture_on(super::wheel_gesture::WheelTarget::TodoDrawer))
            .then_some(height)
    }

    /// Note what of the drawer the pointer at `column`, `row` is on: its
    /// header, its `+N more` (or `less`), an item, its maximize button.
    /// Only an item whose agent can be opened is noted, so only those
    /// light up as clickable. The header lights its fold toggle anywhere
    /// but on the buttons that sit in its row, so only the one under the
    /// pointer lights; the header's row and the history row fill
    /// wherever the pointer is on them.
    fn hover_todo_drawer(&mut self, on_header: bool, column: u16, row: u16) {
        let on_more = super::contains(self.todo_drawer.more_row, column, row);
        self.hover_todo_maximize(column, row);
        let on_maximize = self.todo_drawer.maximize_hovered;
        self.todo_drawer.more_hovered = on_more;
        self.todo_drawer.hovered = on_header && !on_more && !on_maximize;
        self.todo_drawer.header_hovered = on_header;
        let history = self.todo_drawer.history_row;
        self.todo_drawer.history_hovered = super::contains(history, column, row);
        let item = self
            .todo_drawer
            .item_hits
            .iter()
            .enumerate()
            .find(|(_, (area, _))| super::contains(Some(*area), column, row));
        self.todo_drawer.hovered_item = item
            .filter(|(_, (_, hit))| match hit {
                TodoHit::Item { assignee, .. } => assignee
                    .as_deref()
                    .is_some_and(|a| self.assignee_agent(a).is_some()),
                TodoHit::Merge(_) => true,
            })
            .map(|(at, _)| at);
    }

    /// Record where the header's `+N more` slot went this frame, whether
    /// it read `+N more` or `less`.
    pub(crate) fn note_todo_more(&mut self, more: Option<Rect>) {
        self.todo_drawer.more_row = more;
        if more.is_none() {
            self.todo_drawer.more_hovered = false;
        }
    }

    /// Whether the pointer is on the header's `+N more` slot (`less` too).
    #[must_use]
    pub(crate) const fn todo_more_hovered(&self) -> bool {
        self.todo_drawer.more_hovered
    }

    /// The item under the pointer, by its place among those drawn.
    #[must_use]
    pub(crate) const fn todo_hovered_item(&self) -> Option<usize> {
        self.todo_drawer.hovered_item
    }

    /// Where the drawer's rows the wheel scrolls were drawn last frame;
    /// `None` when they all fit.
    #[must_use]
    pub(crate) const fn todo_scroll_rows(&self) -> Option<Rect> {
        self.todo_drawer.scroll_rows
    }

    /// Record the drawer's first entry as drawn, kept inside its entries,
    /// and where its scrolled rows were drawn (`None` when they all fit).
    pub(crate) fn set_todo_history_scroll(&mut self, first: usize, rows: Option<Rect>) {
        self.todo_drawer.history_scroll = first;
        self.todo_drawer.scroll_rows = rows;
    }

    /// Record where each item's and merge's rows were drawn this frame,
    /// with what a click on them opens.
    pub(crate) fn set_todo_item_hits(&mut self, hits: Vec<(Rect, TodoHit)>) {
        self.todo_drawer.item_hits = hits;
    }

    /// Record where the drawer drew its history row this frame.
    pub(crate) fn set_todo_history_row(&mut self, row: Option<Rect>) {
        self.todo_drawer.history_row = row;
        if row.is_none() {
            self.todo_drawer.history_hovered = false;
        }
    }

    /// Note when the items of `agent`'s list `todos` went into progress,
    /// forgetting those that left it.
    pub(super) fn time_todos(&mut self, agent: &str, todos: &[TodoView]) {
        let now = self.input_now();
        let started = &mut self.todo_drawer.started;
        started.retain(|(owner, content), _| {
            owner != agent
                || todos
                    .iter()
                    .any(|todo| todo.state == TodoState::InProgress && &todo.content == content)
        });
        for todo in todos.iter().filter(|t| t.state == TodoState::InProgress) {
            started
                .entry((agent.to_string(), todo.content.clone()))
                .or_insert(now);
        }
    }

    /// Take a mouse event aimed at the drawer. Returns whether the drawer
    /// used it: a left press on its header, its `+N more` or `less`, its
    /// history row or an item, or the wheel over rows it scrolls.
    pub(super) fn todo_drawer_mouse(
        &mut self,
        kind: MouseEventKind,
        column: u16,
        row: u16,
    ) -> bool {
        let on_header = super::contains(self.todo_drawer.header, column, row);
        if matches!(kind, MouseEventKind::Down(MouseButton::Left))
            && self.click_todo_maximize(column, row)
        {
            return true;
        }
        match kind {
            MouseEventKind::Down(MouseButton::Left)
                if super::contains(self.todo_drawer.more_row, column, row) =>
            {
                self.clear_selection();
                self.toggle_todo_more();
                true
            }
            MouseEventKind::Down(MouseButton::Left)
                if super::contains(self.todo_drawer.history_row, column, row) =>
            {
                self.clear_selection();
                self.toggle_todo_history();
                true
            }
            MouseEventKind::Down(MouseButton::Left) if on_header => {
                self.clear_selection();
                self.toggle_todo_drawer();
                self.todo_drawer.hovered = true;
                self.todo_drawer.header_hovered = true;
                true
            }
            MouseEventKind::Down(MouseButton::Left) => self.press_todo_body(column, row),
            MouseEventKind::ScrollUp | MouseEventKind::ScrollDown
                if super::contains(self.todo_drawer.scroll_rows, column, row) =>
            {
                self.scroll_todo_drawer(kind == MouseEventKind::ScrollDown, 1)
            }
            MouseEventKind::Moved | MouseEventKind::Up(_) => {
                self.hover_todo_drawer(on_header, column, row);
                false
            }
            _ => false,
        }
    }
}

mod assignee;
mod maximize;
mod merges;
mod paging;
mod press;
mod scroll;
