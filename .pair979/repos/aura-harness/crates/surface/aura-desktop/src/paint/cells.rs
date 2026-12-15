//! A row of cells painted on its own, for what lays rows out in cells
//! outside the grid: the native chat's steps, diffs and shell runs.

use super::brush::{marks_on, Brush, Row};
use crate::grid::{Metrics, Palette};
use crate::scene::Layers;
use crate::text::TextSystem;
use aura_ui_terminal::zui_look::regions;
use ratatui::buffer::Buffer;

/// The first row of `buffer` painted with the grid's brush, its first
/// cell at `x`, the row's top at 0. Its regions (centred icons, held
/// shimmers) are taken out of it first, as the grid's are.
pub fn paint_cells(
    text: &mut TextSystem,
    (metrics, palette): (Metrics, Palette),
    x: f32,
    buffer: &mut Buffer,
    out: &mut Layers,
) {
    let marks = marks_on(&regions::collect(buffer), 0);
    let width = usize::from(buffer.area.width);
    let cells = buffer.content.get(..width).unwrap_or(&buffer.content);
    let mut brush = Brush {
        text,
        metrics,
        palette,
        origin: x,
        corner: 0,
    };
    let looks = brush.marked_looks(cells, &marks);
    let row = Row {
        cells,
        looks: &looks,
    };
    brush.backgrounds(out, &row, 0..cells.len());
    brush.cells(out, &row, 0..cells.len(), &[]);
}
