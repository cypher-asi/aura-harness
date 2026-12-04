//! Loading the drawer's open to-dos a page at a time past its first view,
//! scrolling what was loaded, and the header's `+N more` slot, which
//! reads `less` once they are loaded.

use super::super::App;
#[cfg(test)]
use ratatui::layout::Rect;

/// Open to-dos each click on `+N more` (or `Alt+M`) loads; `less` in its
/// place (or `Alt+L`) goes back to the view before the first.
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
    /// The first active entry the default view left out, which `+N more`
    /// brings into view
    pub(super) first_hidden: Option<usize>,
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
        // The default view may leave out only merges, or items it skipped
        // for ones that matter more: `+N more` still brings them in.
        let left_out = loaded.is_none() && drawn.first_hidden.is_some();
        if (now >= total && !left_out) || self.todo_drawer.folded {
            return false;
        }
        let default_open = match &self.todo_drawer.paging {
            Some(paging) if loaded.is_some() => paging.default_open,
            _ => {
                // The window starts where the default view had it, or
                // above it at the first entry it left out, so what `+N
                // more` counted comes into view.
                self.todo_drawer.history_scroll = drawn
                    .first_hidden
                    .map_or(drawn.first, |hidden| hidden.min(drawn.first));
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
    /// open to-dos among them, how many entries, and the first active
    /// entry it left out.
    pub(crate) fn note_todo_window(
        &mut self,
        (first, open, page, first_hidden): (usize, usize, usize, Option<usize>),
    ) {
        self.todo_drawer.drawn = Drawn {
            first,
            open,
            page,
            first_hidden,
        };
    }

    /// Whether the header's `+N more` slot reads `less`: pages are loaded
    /// for the list on screen and the drawer is not maximized, which
    /// loads them itself.
    #[must_use]
    pub(crate) fn todo_shows_less(&self) -> bool {
        self.todo_loaded().is_some() && !self.todo_drawer_maximized()
    }

    /// While the slot reads `less`, the count whose `+N more` it takes
    /// the width of: the open to-dos the first view would leave out, as
    /// the list stands now, at least one.
    #[must_use]
    pub(crate) fn todo_less_width_of(&self) -> Option<usize> {
        if !self.todo_shows_less() {
            return None;
        }
        let paging = self.todo_drawer.paging.as_ref()?;
        let open = self
            .hud
            .todos
            .iter()
            .filter(|t| !t.state.is_closed())
            .count();
        Some(open.saturating_sub(paging.default_open).max(1))
    }

    /// Back to the view the drawer had before `+N more` loaded more
    /// (`less`, `Alt+L`), with `+N more` again. Returns whether more
    /// were loaded; a maximized drawer, which loads them itself, keeps them.
    pub(crate) fn show_less_todos(&mut self) -> bool {
        if !self.todo_shows_less() {
            return false;
        }
        self.reset_todo_paging();
        true
    }

    /// A press on the header's slot: `less` goes back to the first view,
    /// `+N more` loads the next page.
    pub(super) fn toggle_todo_more(&mut self) {
        if !self.show_less_todos() {
            self.load_more_todos();
        }
    }

    /// Where the header's `+N more` slot was drawn in the last frame.
    #[cfg(test)]
    pub(crate) const fn todo_more_cell(&self) -> Option<Rect> {
        self.todo_drawer.more_row
    }
}
