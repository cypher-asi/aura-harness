//! How far the chat runs past its body's cells, into the border rows
//! above and below them.
//!
//! The body is the cells inside the chat panel's border. A border row
//! draws its line through the middle of its cells, so a chat cut at the
//! body's cells leaves half a row blank before each line: above the
//! first message, and between the last one and the rule on the input or
//! the drawer under the chat. Here the chat runs on to each line,
//! stopping on the stroke's edge so no text covers it, and across a
//! border row a theme without borders leaves blank. A row holding
//! anything else (the `↓ 3 lines below` label, a menu) keeps the chat
//! out of the cells from its first such cell to its last. A list docked
//! under the chat keeps off the chat's bottom line, label or not: it
//! starts under the row rather than on its stroke (`paint::bands::pitch`),
//! so the label sits clear of both the chat and the list's header, and
//! showing or hiding it moves neither.

use super::pixels::pixels_of;
use crate::geom::{Point, Rectangle};
use crate::grid::Metrics;
use crate::shapes::horizontal_line;
use ratatui::buffer::Cell;
use ratatui::layout::Rect;
use std::ops::Range;

#[cfg(test)]
mod tests;

/// The grid's cells as last drawn, `cols` to a row: what the border
/// rows around the chat hold. Empty, nothing is reached into.
#[derive(Debug, Clone, Copy, Default)]
pub struct GridCells<'a> {
    pub cells: &'a [Cell],
    pub cols: u16,
}

impl<'a> GridCells<'a> {
    /// The cell at column `x` of row `y`, when the grid has it.
    fn at(self, x: u16, y: u16) -> Option<&'a Cell> {
        let index = usize::from(y) * usize::from(self.cols) + usize::from(x);
        (x < self.cols).then(|| self.cells.get(index)).flatten()
    }
}

/// Where the chat may paint this frame, in the window's pixels.
#[derive(Debug, Clone, PartialEq)]
pub(super) struct Rims {
    /// The top and bottom the blocks run between
    pub top: f32,
    pub bottom: f32,
    /// Pixels of the border rows open to the chat, as
    /// `[left, top, right, bottom]`: those of the row above the body,
    /// then from [`Self::first_below`] those of the row below it
    pub strips: Vec<[i32; 4]>,
    pub first_below: usize,
}

/// What a border row beside the body holds, at the body's first column.
#[derive(Debug, Clone, Copy, PartialEq)]
enum Border {
    /// A line across it, its top and bottom pixels
    Stroke(f32, f32),
    /// Nothing: the chat takes the whole row
    Blank,
}

impl Rims {
    /// The rims of `body`, whose cells open to the chat are `clip`, with
    /// the border rows read from `grid`, painted from `origin`.
    pub(super) fn of(
        body: Rect,
        clip: &[Rect],
        grid: GridCells<'_>,
        (origin, metrics): (Point, &Metrics),
    ) -> Self {
        let [_, body_top, _, body_bottom] = pixels_of(body, (origin, metrics));
        let mut rims = Self {
            top: body_top,
            bottom: body_bottom,
            strips: Vec::new(),
            first_below: 0,
        };
        let at = (origin, metrics);
        if let Some(row) = body.y.checked_sub(1) {
            if let Some((border, open)) = reach(body, row, grid, at) {
                let [_, row_top, _, _] = pixels_of(
                    Rect {
                        y: row,
                        height: 1,
                        ..body
                    },
                    at,
                );
                rims.top = match border {
                    Border::Stroke(_, below) => below,
                    Border::Blank => row_top,
                };
                let touching = clip.iter().filter(|rect| rect.y == body.y);
                rims.open(touching, &open, (rims.top, body_top), at);
            }
        }
        rims.first_below = rims.strips.len();
        if let Some((border, open)) = reach(body, body.bottom(), grid, at) {
            let row = Rect {
                y: body.bottom(),
                height: 1,
                ..body
            };
            let [_, _, _, row_bottom] = pixels_of(row, at);
            rims.bottom = match border {
                Border::Stroke(above, _) => above,
                Border::Blank => row_bottom,
            };
            let touching = clip.iter().filter(|rect| rect.bottom() == body.bottom());
            rims.open(touching, &open, (body_bottom, rims.bottom), at);
        }
        rims
    }

    /// Open the pixels from `y0` to `y1` under the columns of each of
    /// `touching` that are also in `open`.
    #[allow(clippy::cast_possible_truncation)]
    fn open<'r>(
        &mut self,
        touching: impl Iterator<Item = &'r Rect>,
        open: &[Range<u16>],
        (y0, y1): (f32, f32),
        at: (Point, &Metrics),
    ) {
        if y1 <= y0 {
            return;
        }
        for rect in touching {
            for columns in open {
                let (start, end) = (rect.x.max(columns.start), rect.right().min(columns.end));
                if start >= end {
                    continue;
                }
                let cells = Rect::new(start, rect.y, end - start, 1);
                let [x0, _, x1, _] = pixels_of(cells, at);
                self.strips
                    .push([x0 as i32, y0 as i32, x1 as i32, y1 as i32]);
            }
        }
    }
}

/// What border row `row` holds across `body`'s columns, and the columns
/// the chat may run into: all of them but the span from the first cell
/// not of the row's kind to the last. `None` when the row is neither a
/// line nor blank at the body's first column, or is off the grid.
fn reach(
    body: Rect,
    row: u16,
    grid: GridCells<'_>,
    (origin, metrics): (Point, &Metrics),
) -> Option<(Border, Vec<Range<u16>>)> {
    let cell_of = |x: u16| {
        Rectangle::new(
            Point::new(
                origin.x + f32::from(x) * metrics.cell.width,
                origin.y + f32::from(row) * metrics.cell.height,
            ),
            metrics.cell,
        )
    };
    let kind = |x: u16| {
        let symbol = grid.at(x, row)?.symbol();
        if symbol.trim().is_empty() {
            return Some(Border::Blank);
        }
        let mut chars = symbol.chars();
        let line = chars.next().filter(|_| chars.next().is_none())?;
        horizontal_line(line, cell_of(x)).map(|(top, bottom)| Border::Stroke(top, bottom))
    };
    let border = kind(body.x)?;
    let alike = |x: u16| {
        matches!(
            (kind(x), border),
            (Some(Border::Blank), Border::Blank) | (Some(Border::Stroke(..)), Border::Stroke(..))
        )
    };
    let columns = body.x..body.right();
    let first = columns.clone().find(|&x| !alike(x));
    let last = columns.clone().rev().find(|&x| !alike(x));
    let open = match (first, last) {
        (Some(first), Some(last)) => vec![body.x..first, last + 1..body.right()],
        _ => vec![columns],
    };
    Some((border, open))
}
