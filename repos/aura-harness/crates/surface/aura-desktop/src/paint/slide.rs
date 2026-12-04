//! The chat's body drawn part of a row up while it scrolls by pixels.

use aura_ui_terminal::ProseRow;
use ratatui::buffer::Cell;
use ratatui::layout::Rect;

/// The chat's body, part of a row up from where its cells are.
#[derive(Clone, Copy)]
pub struct Slide<'a> {
    /// The body, in cells
    pub body: Rect,
    /// Pixels higher, less than a row
    pub by: i32,
    /// The row below the body's last, which comes into view: its cells,
    /// as wide as the grid, and its prose
    pub next: &'a [Cell],
    pub next_prose: Option<&'a ProseRow>,
}
