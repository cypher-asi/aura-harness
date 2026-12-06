//! A press on the to-do drawer's rows: it starts selecting their text,
//! and on an item or a merge it keeps what a click opens until the button
//! comes up (`app::dock_selection`). A drag selects; a click opens. In
//! rows that scroll, the selection scrolls with them (`app::dock_scroll`).

use super::TodoHit;
use crate::app::dock_selection::HeldClick;
use crate::app::DockList;
use crate::app::{contains, App};
use ratatui::layout::{Position, Rect};

impl App {
    /// Record where the drawer drew its rows this frame, inside its
    /// borders; `None` when it was not drawn.
    pub(crate) fn set_todo_drawer_body(&mut self, body: Option<Rect>) {
        self.todo_drawer.body = body;
    }

    /// The drawer's rows as last drawn, inside its borders.
    #[must_use]
    pub(in crate::app) const fn todo_drawer_body(&self) -> Option<Rect> {
        self.todo_drawer.body
    }

    /// A left press on the drawer's rows, off the header's controls:
    /// a selection starts there, and on an item or a merge the click
    /// waits for the release. Returns whether the press was the drawer's.
    pub(super) fn press_todo_body(&mut self, column: u16, row: u16) -> bool {
        let at = Position::new(column, row);
        let Some(body) = self.todo_drawer.body.filter(|body| body.contains(at)) else {
            return false;
        };
        let hit = self
            .todo_hit_at(column, row)
            .cloned()
            .map(HeldClick::TodoItem);
        self.start_dock_selection((Some(DockList::TodoDrawer), body), at, hit);
        true
    }

    /// The item or merge whose rows were drawn at a screen cell in the
    /// last frame.
    pub(in crate::app) fn todo_hit_at(&self, column: u16, row: u16) -> Option<&TodoHit> {
        self.todo_drawer
            .item_hits
            .iter()
            .find(|(area, _)| contains(Some(*area), column, row))
            .map(|(_, hit)| hit)
    }

    /// Open what a click on a drawer row opens: an item the agent it was
    /// given to, a merge the merge runner's panel at its run. An item
    /// given to no agent, or to one not listed, opens nothing.
    pub(in crate::app) fn open_todo_hit(&mut self, hit: TodoHit) {
        match hit {
            TodoHit::Item { assignee, .. } => {
                if let Some((id, name)) = assignee.as_deref().and_then(|a| self.assignee_agent(a)) {
                    self.open_assigned_agent(&id, &name);
                }
            }
            TodoHit::Merge(entry_id) => self.open_merge_runner_at(&entry_id),
        }
    }
}
