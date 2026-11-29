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
//! cancelled) sit under its "Finished to-dos" row, folded by default: a
//! click on that row, `Alt+H` or `/todos history` opens or folds it. An
//! opened history starts the drawer at its row, so the closed items show
//! however many are still open, and the wheel over the drawer's rows
//! scrolls them; elsewhere the wheel is the chat's.
//!
//! Past its first view, a left press on `+N more` (or `Alt+M`) loads the
//! next [`paging::TODO_PAGE`] items still open, for the agent on screen; the
//! drawer then scrolls them with the wheel and `Alt+PgUp`/`PgDn`. Folding
//! it, another agent's list or a list that fits the first view again
//! goes back to that view.
//!
//! Mouse: a left press on the header row folds or opens the drawer, one
//! on the history row its history, one on an item opens the agent it was
//! given to (nothing for an item given to no agent). The drawer has no
//! highlight, so no key opens an item and the wheel moves none. A pointer move over the header
//! lights its toggle and is never used up, so the rest of the screen
//! still sees where the pointer went.
//!
//! Each item still open shows the agent it was given to ([`TodoAgent`]):
//! its code, whether it works, and how long the item has been in
//! progress, timed from when this app first saw it so.

use super::App;
use crate::events::{AgentSummary, TodoState, TodoView};
use crossterm::event::{MouseButton, MouseEventKind};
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
    /// Whether the pointer is over the header
    hovered: bool,
    /// Whether the history of closed items is open
    history_open: bool,
    /// Where the history row was drawn in the last frame
    history_row: Option<Rect>,
    /// The plan row in the last frame, with the plan's path
    plan_row: Option<(Rect, String)>,
    /// Whether the pointer is on the plan row
    plan_hovered: bool,
    /// First entry shown while the history is open: the history row when
    /// it opens, then wherever the wheel moves it
    history_scroll: usize,
    /// Where the rows the wheel scrolls were drawn in the last frame;
    /// `None` while they all fit or the history is folded
    scroll_rows: Option<Rect>,
    /// Each item's rows in the last frame, with the agent it was given to
    item_hits: Vec<(Rect, Option<String>)>,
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

    /// Whether the drawer has anything to show: an agent's list with an
    /// item still open, or any list while the drawer is forced. In a
    /// channel that is its coordinator's list; screens with no agent,
    /// CHANNELS with no channel open among them, have no to-dos.
    #[must_use]
    pub(crate) fn todo_drawer_shown(&self) -> bool {
        if self.no_agent_on_screen() {
            return false;
        }
        self.hud.has_open_todos() || (self.todo_drawer.forced && !self.hud.todos.is_empty())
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
        }
    }

    /// Pointer state that changes how the drawer looks, so a move that
    /// leaves it as it was skips a redraw.
    pub(super) const fn todo_drawer_pointer_state(&self) -> (bool, bool) {
        (self.todo_drawer.hovered, self.todo_drawer.maximize_hovered)
    }

    /// Forget the pointer over the drawer, as when the mouse went
    /// somewhere the drawer can't follow.
    pub(super) fn drop_todo_drawer_hover(&mut self) {
        self.todo_drawer.hovered = false;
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

    /// Open or fold the history of closed items (`Alt+H`, `/todos
    /// history`, a click on its row). Returns whether there was one. An
    /// opened history starts at its own row, so its items show at once.
    pub(crate) fn toggle_todo_history(&mut self) -> bool {
        if !self.hud.todos.iter().any(|todo| todo.state.is_closed()) {
            return false;
        }
        let drawer = &mut self.todo_drawer;
        drawer.history_open = !drawer.history_open;
        drawer.history_scroll = if drawer.history_open {
            self.hud
                .todos
                .iter()
                .filter(|t| !t.state.is_closed())
                .count()
        } else {
            0
        };
        true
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
    /// header, its `+N more`, an item, its maximize button.
    fn hover_todo_drawer(&mut self, on_header: bool, column: u16, row: u16) {
        let on_more = super::contains(self.todo_drawer.more_row, column, row);
        self.todo_drawer.more_hovered = on_more;
        self.todo_drawer.hovered = on_header && !on_more;
        self.todo_drawer.hovered_item = self
            .todo_drawer
            .item_hits
            .iter()
            .position(|(area, _)| super::contains(Some(*area), column, row));
        let plan = self.todo_drawer.plan_row.as_ref().map(|(area, _)| *area);
        self.todo_drawer.plan_hovered = super::contains(plan, column, row);
        self.hover_todo_maximize(column, row);
    }

    /// Record where the header's `+N more` went this frame.
    pub(crate) fn note_todo_more(&mut self, more: Option<Rect>) {
        self.todo_drawer.more_row = more;
        if more.is_none() {
            self.todo_drawer.more_hovered = false;
        }
    }

    /// Whether the pointer is on the header's `+N more`.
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

    /// Record where each item's rows were drawn this frame, with the
    /// agent it was given to.
    pub(crate) fn set_todo_item_hits(&mut self, hits: Vec<(Rect, Option<String>)>) {
        self.todo_drawer.item_hits = hits;
    }

    /// Record where the drawer drew its history row this frame.
    pub(crate) fn set_todo_history_row(&mut self, row: Option<Rect>) {
        self.todo_drawer.history_row = row;
    }

    /// Record where the plan row went this frame, with the plan's path.
    pub(crate) fn set_todo_plan_row(&mut self, row: Option<(Rect, String)>) {
        if row.is_none() {
            self.todo_drawer.plan_hovered = false;
        }
        self.todo_drawer.plan_row = row;
    }

    /// Whether the pointer is on the plan row.
    #[must_use]
    pub(crate) const fn todo_plan_hovered(&self) -> bool {
        self.todo_drawer.plan_hovered
    }

    /// A left press on the plan row opens the plan. Returns whether it
    /// was one.
    fn click_todo_plan(&mut self, column: u16, row: u16) -> bool {
        let Some((area, path)) = self.todo_drawer.plan_row.clone() else {
            return false;
        };
        if !super::contains(Some(area), column, row) {
            return false;
        }
        self.clear_selection();
        self.open_plan_at(&path, None);
        true
    }

    /// Note when the items of `agent`'s list `todos` went into progress,
    /// forgetting those that left it.
    pub(super) fn time_todos(&mut self, agent: &str, todos: &[TodoView]) {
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
                .or_insert_with(Instant::now);
        }
    }

    /// The agent `todo`, of the list on screen, was given to, if any.
    #[must_use]
    pub(crate) fn todo_agent(&self, todo: &TodoView) -> Option<TodoAgent> {
        let assignee = todo.assignee.as_deref().map(str::trim)?;
        if assignee.is_empty() {
            return None;
        }
        let members = self
            .open_channel()
            .map(|channel| channel.members.as_slice());
        let agent = find_assignee(members.unwrap_or_default(), assignee)
            .or_else(|| find_assignee(&self.agents, assignee));
        let running_for = self
            .todo_drawer
            .started
            .get(&(self.active_agent_id().to_string(), todo.content.clone()))
            .map(Instant::elapsed);
        Some(TodoAgent {
            label: agent
                .and_then(|agent| agent.code.clone())
                .unwrap_or_else(|| assignee.to_string()),
            working: agent.map(|agent| agent.running),
            running_for,
        })
    }

    /// The agent `assignee` names, as `(id, name)`: among the open
    /// channel's members first, then every agent listed.
    pub(in crate::app) fn assignee_agent(&self, assignee: &str) -> Option<(String, String)> {
        let assignee = assignee.trim();
        if assignee.is_empty() {
            return None;
        }
        let members = self
            .open_channel()
            .map(|channel| channel.members.as_slice());
        find_assignee(members.unwrap_or_default(), assignee)
            .or_else(|| find_assignee(&self.agents, assignee))
            .map(|agent| (agent.id.clone(), agent.name.clone()))
    }

    /// Take a mouse event aimed at the drawer. Returns whether the drawer
    /// used it: a left press on its header, its history row or an item,
    /// or the wheel over rows it scrolls.
    pub(super) fn todo_drawer_mouse(
        &mut self,
        kind: MouseEventKind,
        column: u16,
        row: u16,
    ) -> bool {
        let on_header = super::contains(self.todo_drawer.header, column, row);
        if matches!(kind, MouseEventKind::Down(MouseButton::Left))
            && (self.click_todo_maximize(column, row) || self.click_todo_plan(column, row))
        {
            return true;
        }
        match kind {
            MouseEventKind::Down(MouseButton::Left)
                if super::contains(self.todo_drawer.more_row, column, row) =>
            {
                self.clear_selection();
                self.load_more_todos();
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
                true
            }
            MouseEventKind::Down(MouseButton::Left) => self.click_todo_item(column, row),
            MouseEventKind::ScrollUp | MouseEventKind::ScrollDown
                if super::contains(self.todo_drawer.scroll_rows, column, row) =>
            {
                let scroll = &mut self.todo_drawer.history_scroll;
                *scroll = if kind == MouseEventKind::ScrollUp {
                    scroll.saturating_sub(1)
                } else {
                    scroll.saturating_add(1)
                };
                true
            }
            MouseEventKind::Moved | MouseEventKind::Up(_) => {
                self.hover_todo_drawer(on_header, column, row);
                false
            }
            _ => false,
        }
    }

    /// A left press on an item opens the agent it was given to. An item
    /// given to no agent, or to one not listed, opens nothing, but the
    /// press is still the drawer's.
    fn click_todo_item(&mut self, column: u16, row: u16) -> bool {
        let Some(assignee) = self
            .todo_drawer
            .item_hits
            .iter()
            .find(|(area, _)| super::contains(Some(*area), column, row))
            .map(|(_, assignee)| assignee.clone())
        else {
            return false;
        };
        self.clear_selection();
        if let Some((id, name)) = assignee.as_deref().and_then(|a| self.assignee_agent(a)) {
            self.open_assigned_agent(&id, &name);
        }
        true
    }
}

mod maximize;
#[cfg(test)]
pub(crate) use maximize::{MAXIMIZE, RESTORE};
mod paging;

/// The agent `assignee` names among `agents`: the one with that code, else
/// the only instance of that permanent agent or the only one by that name.
fn find_assignee<'a>(agents: &'a [AgentSummary], assignee: &str) -> Option<&'a AgentSummary> {
    let by_code = agents.iter().find(|agent| {
        agent
            .code
            .as_deref()
            .is_some_and(|code| code.eq_ignore_ascii_case(assignee))
    });
    by_code.or_else(|| {
        let mut named = agents.iter().filter(|agent| {
            agent.definition.as_deref() == Some(assignee) || agent.name == assignee
        });
        match (named.next(), named.next()) {
            (Some(only), None) => Some(only),
            _ => None,
        }
    })
}
