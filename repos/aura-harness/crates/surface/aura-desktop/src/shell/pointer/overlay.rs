//! The pointer over the popups: the right-click menu, the hover cards,
//! the context card and the slash and mention menus. The window paints
//! them over everything (`paint::OverlayLayer`), the chat, the input, a
//! canvas, the panels' title bars and the lists drawn taller than their
//! cells included, so where a popup is the pointer goes to the terminal
//! UI's plain grid cell, as the popup is drawn there, not to what is
//! painted under it.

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
        let cell = (self.metrics).cell_at(self.grid_area(), self.cols, self.rows, in_grid);
        overlay.covers(cell).then_some(cell)
    }
}
