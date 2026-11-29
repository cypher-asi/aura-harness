//! The drawer maximized: its `⤢` button, left of the fold toggle, grows
//! it to the whole height of the chat panel below the panel's header,
//! the input still under it; `⤡` (or Esc) puts it back. Folding it while
//! maximized folds it, and opening it again maximizes it again.
//!
//! Maximized, the drawer loads its open to-dos a page at a time as the
//! `+N more` row comes into view ([`super::TODO_PAGE`]), so the whole list
//! is reached by scrolling.

use super::super::App;
use crossterm::event::{KeyCode, KeyEvent};
use ratatui::layout::Rect;

/// The maximize button's name, shown while the pointer is over it.
pub(crate) const MAXIMIZE: &str = "Maximize";
/// The same button's name while the drawer is maximized.
pub(crate) const RESTORE: &str = "Restore";

impl App {
    /// Whether the drawer fills the chat panel: maximized and open.
    #[must_use]
    pub(crate) const fn todo_drawer_maximized(&self) -> bool {
        self.todo_drawer.maximized && !self.todo_drawer.folded
    }

    /// Maximize the drawer, opening it, or put it back to its height,
    /// in its first view.
    pub(crate) fn toggle_todo_maximized(&mut self) {
        let drawer = &mut self.todo_drawer;
        drawer.maximized = !drawer.maximized || drawer.folded;
        drawer.folded = false;
        if !drawer.maximized {
            self.reset_todo_paging();
        }
    }

    /// Esc on an empty input puts a maximized drawer back. Returns
    /// whether it did.
    pub(in crate::app) fn esc_restores_todo_drawer(&mut self, key: KeyEvent) -> bool {
        let restores = key.code == KeyCode::Esc
            && key.modifiers.is_empty()
            && self.input.text.is_empty()
            && self.todo_drawer_maximized();
        if restores {
            self.toggle_todo_maximized();
        }
        restores
    }

    /// Record where the maximize button was drawn this frame.
    pub(crate) fn set_todo_maximize_cell(&mut self, cell: Option<Rect>) {
        self.todo_drawer.maximize_cell = cell;
        if cell.is_none() {
            self.todo_drawer.maximize_hovered = false;
        }
    }

    /// The name of the maximize button while the pointer is over it.
    #[must_use]
    pub(crate) fn todo_maximize_tooltip(&self) -> Option<(Rect, &'static str)> {
        let cell = self.todo_drawer.maximize_cell?;
        let name = if self.todo_drawer_maximized() {
            RESTORE
        } else {
            MAXIMIZE
        };
        self.todo_drawer.maximize_hovered.then_some((cell, name))
    }

    /// A left press on the maximize button. Returns whether it was one.
    pub(super) fn click_todo_maximize(&mut self, column: u16, row: u16) -> bool {
        if !super::super::contains(self.todo_drawer.maximize_cell, column, row) {
            return false;
        }
        self.clear_selection();
        self.toggle_todo_maximized();
        true
    }

    /// Note whether the pointer at `column`, `row` is over the button.
    pub(super) fn hover_todo_maximize(&mut self, column: u16, row: u16) {
        self.todo_drawer.maximize_hovered =
            super::super::contains(self.todo_drawer.maximize_cell, column, row);
    }
}
