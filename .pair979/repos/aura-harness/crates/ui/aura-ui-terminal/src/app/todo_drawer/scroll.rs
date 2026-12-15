//! Scrolling the drawer's entries with the wheel and `Alt+PgUp`/`PgDn`.
//!
//! The drawer scrolls whenever it leaves entries out: its picked default
//! view, an opened history, or the pages `+N more` loaded. The first
//! notch over the picked view turns it into a window from the first
//! entry it drew, which the wheel then moves an entry at a time and the
//! keys a page at a time. That window is kept for the agent whose list
//! it is, until the drawer goes back to its default view
//! (`App::reset_todo_paging`): folded, `less`, the history opened or
//! folded, or another agent's list on screen.
//!
//! A selection in the drawer's rows stays on its text as they scroll
//! (`app::dock_scroll`); one held past their top or bottom scrolls them.

use super::super::{App, DockList};

impl App {
    /// Scroll the drawer's rows `by` entries, `down` or up, while they
    /// scroll. Returns whether they do.
    pub(crate) fn scroll_todo_drawer(&mut self, down: bool, by: usize) -> bool {
        if self.todo_drawer.scroll_rows.is_none() {
            return false;
        }
        // A selection in the rows scrolls with them; any other docked one
        // would sit on rows scrolled under it.
        self.keep_or_clear_docked_selection(DockList::TodoDrawer);
        if !self.todo_scrolled() {
            self.rebase_docked_selection(DockList::TodoDrawer);
        }
        let agent = self.active_agent_id().to_string();
        let drawer = &mut self.todo_drawer;
        drawer.scrolled = Some(agent);
        let scroll = &mut drawer.history_scroll;
        *scroll = if down {
            scroll.saturating_add(by)
        } else {
            scroll.saturating_sub(by)
        };
        true
    }

    /// Scroll the drawer's rows a page up or `down`, as the wheel does,
    /// while they scroll (`Alt+PgUp`, `Alt+PgDn`). Returns whether they do.
    pub(crate) fn page_todo_drawer(&mut self, down: bool) -> bool {
        let page = self.todo_drawer.drawn.page.max(1);
        self.scroll_todo_drawer(down, page)
    }

    /// Whether the wheel or the keys scrolled the list on screen out of
    /// the picked default view, so the drawer shows a window from
    /// [`Self::todo_history_scroll`].
    #[must_use]
    pub(crate) fn todo_scrolled(&self) -> bool {
        self.todo_drawer.scrolled.as_deref() == Some(self.active_agent_id())
    }
}
