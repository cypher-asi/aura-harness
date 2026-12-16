//! A menu a click opens goes where the front end paints the pointer.
//!
//! A front end that paints lists taller than their cells (`list_bands`)
//! or slides the chat by the pixel names, in its mouse events, the cell
//! of what it painted under the pointer: a list row there may be many
//! grid rows above the plain grid's cell at that pixel. The menu is not
//! part of the list; it is painted over the plain grid, so opened at the
//! event's cell it would show far from the pointer. The front end tells
//! where the pointer is on the plain grid
//! ([`App::set_pointer_painted_at`]), and a menu the event opened at its
//! own cell is anchored there instead. What the menu was opened on is
//! still picked from the event's cell.
//!
//! Invariants:
//! - Without a painted cell, as in a terminal, nothing moves.
//! - Only a menu the event opened moves: one open before it, its submenu
//!   opened by the event included, keeps its place.
//! - A menu anchored elsewhere than the event's cell (a dropdown at its
//!   button) keeps its anchor.

use super::App;
use crossterm::event::MouseEvent;
use ratatui::layout::Position;

impl App {
    /// Tell the grid cell the pointer is painted over, for a front end
    /// whose mouse events name another cell there (the list row painted
    /// under the pointer); `None` where they agree. A menu a click opens
    /// at its own cell opens at this one instead.
    pub fn set_pointer_painted_at(&mut self, cell: Option<Position>) {
        self.host.pointer_cell = cell;
    }

    /// Handle `mouse`, then anchor a menu it opened at its own cell where
    /// the pointer is painted.
    pub(super) fn mouse_placing_menu(&mut self, mouse: MouseEvent) {
        let before = self
            .context_menu
            .as_ref()
            .map(|menu| (menu.target.clone(), menu.anchor));
        self.mouse(mouse);
        let Some(painted) = self.host.pointer_cell else {
            return;
        };
        let Some(menu) = self.context_menu.as_mut() else {
            return;
        };
        let kept = before
            .as_ref()
            .is_some_and(|(target, anchor)| *target == menu.target && *anchor == menu.anchor);
        if !kept && menu.anchor == Position::new(mouse.column, mouse.row) {
            menu.anchor = painted;
        }
    }
}
