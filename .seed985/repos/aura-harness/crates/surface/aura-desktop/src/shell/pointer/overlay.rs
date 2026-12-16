//! The pointer over the popups: the right-click menu, the hover cards,
//! the context card and the slash and mention menus. The window paints
//! them over everything (`paint::OverlayLayer`), the chat, the input, a
//! canvas, the panels' title bars and the lists drawn taller than their
//! cells included, so where a popup is the pointer goes to the terminal
//! UI's plain grid cell, as the popup is drawn there, not to what is
//! painted under it. A right-click menu's card is painted taller than
//! its cells, so over it the pointer goes to the cell of the item
//! painted there (`OverlayLayer::menu_cell_at`).

use super::super::Shell;
use crate::geom::Point;
use ratatui::layout::Position;

impl Shell {
    /// The grid cell at `in_grid`, on the grid's part of the window, when
    /// a popup is drawn over it.
    pub(in crate::shell) fn on_overlay(&self, in_grid: Point) -> Option<Position> {
        let overlay = self.painter.overlay();
        if overlay.is_empty() {
            return None;
        }
        let area = self.grid_area();
        let origin = self.metrics.origin(area, self.cols);
        // A menu's card is painted taller than its cells.
        if let Some(cell) = overlay.menu_cell_at(in_grid, origin, self.metrics.cell, area.height) {
            return Some(cell);
        }
        let cell = (self.metrics).cell_at(area, self.cols, self.rows, in_grid);
        // Off its card a menu's cells are what is painted there: the
        // frame's corner takes the press and runs nothing.
        if let Some(menu) = overlay.menu_over(cell) {
            return Some(Position::new(menu.x, menu.y));
        }
        overlay.covers(cell).then_some(cell)
    }
}
