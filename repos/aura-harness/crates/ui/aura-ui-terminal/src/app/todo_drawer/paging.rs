//! Loading the drawer's open to-dos a page at a time past its first view,
//! and scrolling what was loaded.

use super::super::App;
use ratatui::layout::Rect;

/// Open to-dos each click on `+N more` (or `Alt+M`) loads; `Show less`
/// (or `Alt+L`) goes back to the view before the first.
pub(crate) const TODO_PAGE: usize = 20;

/// How far the user loaded one agent's open to-dos past the drawer's
/// default view.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct Paging {
    /// The agent whose list it is: another agent's list starts afresh
    pub(super) agent: String,
    /// Open to-dos listed
    pub(super) open: usize,
    /// Open to-dos the default view showed when the first page loaded: a
    /// list that shrinks back to that goes back to it
    pub(super) default_open: usize,
}

/// What the drawer showed last frame, for the next page and the keys.
#[derive(Debug, Default, Clone, Copy)]
pub(super) struct Drawn {
    /// First entry shown
    pub(super) first: usize,
    /// Open to-dos shown
    pub(super) open: usize,
    /// Entries shown
    pub(super) page: usize,
    /// Where the `Show less` row went, if it was drawn
    pub(super) less: Option<Rect>,
}

impl App {
    /// How many open to-dos the drawer lists past its default view, for
    /// the list on screen; `None` in the default view.
    #[must_use]
    pub(crate) fn todo_loaded(&self) -> Option<usize> {
        self.todo_drawer
            .paging
            .as_ref()
            .filter(|paging| paging.agent == self.active_agent_id())
            .map(|paging| paging.open)
    }

    /// Load the next [`TODO_PAGE`] open to-dos into the drawer, which
    /// then scrolls from where it was. Returns whether any were left.
    pub(crate) fn load_more_todos(&mut self) -> bool {
        let total = self
            .hud
            .todos
            .iter()
            .filter(|t| !t.state.is_closed())
            .count();
        let drawn = self.todo_drawer.drawn;
        let loaded = self.todo_loaded();
        let now = loaded.unwrap_or(drawn.open);
        if now >= total || self.todo_drawer.folded {
            return false;
        }
        let default_open = match &self.todo_drawer.paging {
            Some(paging) if loaded.is_some() => paging.default_open,
            _ => {
                // The window starts where the default view had it.
                self.todo_drawer.history_scroll = drawn.first;
                drawn.open
            }
        };
        self.todo_drawer.paging = Some(Paging {
            agent: self.active_agent_id().to_string(),
            open: (now + TODO_PAGE).min(total),
            default_open,
        });
        true
    }

    /// Scroll the drawer's rows a page up or `down`, as the wheel does,
    /// while they scroll (`Alt+PgUp`, `Alt+PgDn`). Returns whether they do.
    pub(crate) fn page_todo_drawer(&mut self, down: bool) -> bool {
        if self.todo_drawer.scroll_rows.is_none() {
            return false;
        }
        let step = self.todo_drawer.drawn.page.max(1);
        let scroll = &mut self.todo_drawer.history_scroll;
        *scroll = if down {
            scroll.saturating_add(step)
        } else {
            scroll.saturating_sub(step)
        };
        true
    }

    /// Back to the default view: the window around the item in progress,
    /// or the opened history from its row.
    pub(in crate::app) fn reset_todo_paging(&mut self) {
        self.todo_drawer.paging = None;
        self.todo_drawer.history_scroll = if self.todo_drawer.history_open {
            self.hud
                .todos
                .iter()
                .filter(|t| !t.state.is_closed())
                .count()
        } else {
            0
        };
    }

    /// A new list for the agent on screen: what was loaded stays loaded
    /// while there is more than the default view showed, else the drawer
    /// goes back to it.
    pub(in crate::app) fn fit_todo_paging(&mut self) {
        let open = self
            .hud
            .todos
            .iter()
            .filter(|t| !t.state.is_closed())
            .count();
        let agent = self.active_agent_id().to_string();
        let Some(paging) = self.todo_drawer.paging.as_mut() else {
            return;
        };
        if open <= paging.default_open || paging.agent != agent {
            self.reset_todo_paging();
        } else {
            paging.open = paging.open.min(open);
        }
    }

    /// Record what the drawer showed this frame: its first entry, the
    /// open to-dos among them, how many entries, and where its `Show less`
    /// row went.
    pub(crate) fn note_todo_window(
        &mut self,
        (first, open, page): (usize, usize, usize),
        less: Option<Rect>,
    ) {
        self.todo_drawer.drawn = Drawn {
            first,
            open,
            page,
            less,
        };
        if less.is_none() {
            self.todo_drawer.less_hovered = false;
        }
    }

    /// Back to the view the drawer had before `+N more` loaded more
    /// (`Show less`, `Alt+L`), with `+N more` again. Returns whether more
    /// were loaded; a maximized drawer, which loads them itself, keeps them.
    pub(crate) fn show_less_todos(&mut self) -> bool {
        if self.todo_loaded().is_none() || self.todo_drawer_maximized() {
            return false;
        }
        self.reset_todo_paging();
        self.todo_drawer.less_hovered = false;
        true
    }

    /// A left press on `Show less`. Returns whether it was one.
    pub(super) fn click_todo_less(&mut self, column: u16, row: u16) -> bool {
        if !super::super::contains(self.todo_drawer.drawn.less, column, row) {
            return false;
        }
        self.clear_selection();
        self.show_less_todos();
        true
    }

    /// Note whether the pointer at `column`, `row` is on `Show less`.
    pub(super) fn hover_todo_less(&mut self, column: u16, row: u16) {
        self.todo_drawer.less_hovered =
            super::super::contains(self.todo_drawer.drawn.less, column, row);
    }

    /// Whether the pointer is on `Show less`.
    #[must_use]
    pub(crate) const fn todo_less_hovered(&self) -> bool {
        self.todo_drawer.less_hovered
    }
}
