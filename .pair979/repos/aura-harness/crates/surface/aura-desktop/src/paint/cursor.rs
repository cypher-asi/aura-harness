//! The cursor, in the shape of the input it stands in.
//!
//! - The grid's own input, a terminal's or a tool's, takes a block over
//!   its cell, the character under it cut out ([`Cursor::Block`]).
//! - A list's search row takes the native chat input's caret
//!   ([`Cursor::Caret`]): a bar [`CARET_WIDTH`] wide in the foreground
//!   color, [`CARET_INSET`] short of its row's top and bottom as the row
//!   is painted (a list's row is taller than a cell), after the text
//!   before it as that text is set in the proportional face.
//!
//! Whether it shows this frame, its blink, is the shell's
//! (`Shell::cursor_on`); here it is only drawn.

use super::brush::{content_columns, Brush, Row};
use super::{bands, panels, Painter, View};
use crate::geom::rgba;
use crate::scene::Quad;
use crate::zui_paint;
use ratatui::layout::Position;
use std::ops::Range;

/// How wide the caret's bar is, in pixels, as the chat input's.
const CARET_WIDTH: f32 = 2.0;

/// How far the caret's bar stays from its row's top and bottom, in pixels,
/// as the chat input's.
const CARET_INSET: f32 = 2.0;

/// The cursor on the grid, and what it looks like.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Cursor {
    /// A block over the cell, as a terminal draws its cursor
    Block(Position),
    /// The chat input's bar, before the cell's character
    Caret(Position),
}

impl Cursor {
    /// The cell it stands in.
    #[must_use]
    pub const fn at(self) -> Position {
        match self {
            Self::Block(at) | Self::Caret(at) => at,
        }
    }
}

impl Painter {
    /// Paint `view`'s cursor, when it has one on the grid whose first row
    /// is `top` pixels down the window.
    #[allow(clippy::cast_possible_truncation)]
    pub(super) fn paint_cursor(&mut self, brush: &mut Brush<'_>, view: &View<'_>, top: i32) {
        let Some(cursor) = view.cursor else {
            return;
        };
        let at = cursor.at();
        if at.x >= view.cols || at.y >= view.rows {
            return;
        }
        let width = usize::from(view.cols);
        let start = usize::from(at.y) * width;
        let Some(cells) = view.cells.get(start..start + width) else {
            return;
        };
        match cursor {
            Cursor::Block(_) => {
                let height = view.metrics.cell.height as i32;
                self.scratch.clear();
                brush.cursor(&mut self.scratch, at.x, cells.get(usize::from(at.x)));
                self.frame
                    .extend_lowered(&self.scratch, top + i32::from(at.y) * height);
            }
            Cursor::Caret(_) => {
                let quad = caret(brush, view, cells, at, top);
                self.frame.over.extend(quad);
            }
        }
    }
}

/// The caret's bar at cell `at`, whose screen row's grid cells are
/// `cells`, on a grid whose first row is `top` pixels down the window.
#[allow(clippy::cast_precision_loss)]
fn caret(
    brush: &mut Brush<'_>,
    view: &View<'_>,
    cells: &[ratatui::buffer::Cell],
    at: Position,
    top: i32,
) -> Option<Quad> {
    let shown = panels::shown_row(view.lists, at.y, cells);
    let content = content_of(view, at);
    let looks = brush.looks(&shown);
    let row = Row {
        cells: &shown,
        looks: &looks,
    };
    let x = brush.caret_x(&row, &content, usize::from(at.x)).round();
    let grid = (view.cells, usize::from(view.cols));
    let row_top = |y: u16| top + bands::row_top(view.bands, view.metrics, grid, at.x, y);
    let (y0, y1) = (row_top(at.y) as f32, row_top(at.y + 1) as f32);
    let height = (view.metrics.cell.height - 2.0 * CARET_INSET).min(y1 - y0);
    let y = (y0 + (y1 - y0 - height) / 2.0).round();
    zui_paint::rgba_quad(
        [x, y, x + CARET_WIDTH, y + height],
        rgba(view.palette.fg),
        0,
    )
}

/// The content-face columns of the cursor's row: the panel list's that
/// holds its cell, else the grid's.
fn content_of(view: &View<'_>, at: Position) -> Vec<Range<usize>> {
    let list = view.lists.iter().find(|list| list.holds_cell(at.x, at.y));
    match list {
        Some(list) => list.content(at.y).to_vec(),
        None => content_columns(view.content, usize::from(at.y)),
    }
}
