//! A row of cells painted on its own, for what lays rows out in cells
//! outside the grid: the native chat's steps, diffs and shell runs.

use super::brush::{Brush, Row};
use crate::grid::{Metrics, Palette};
use crate::scene::Layers;
use crate::text::TextSystem;
use ratatui::buffer::Cell;

/// `cells` painted with the grid's brush, the first at `x`, the row's top
/// at 0.
pub fn paint_cells(
    text: &mut TextSystem,
    (metrics, palette): (Metrics, Palette),
    x: f32,
    cells: &[Cell],
    out: &mut Layers,
) {
    let mut brush = Brush {
        text,
        metrics,
        palette,
        origin: x,
        corner: 0,
    };
    let looks = brush.looks(cells);
    let row = Row {
        cells,
        looks: &looks,
    };
    brush.backgrounds(out, &row, 0..cells.len());
    brush.cells(out, &row, 0..cells.len(), &[]);
}
