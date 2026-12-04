// Cell coordinates become pixel positions.
#![allow(clippy::cast_possible_truncation)]

//! Where a panel's grid columns and rows are painted in the window, for
//! what moves rows of the grid after they are painted: a list folding
//! ([`super::fold`]) and the input box sliding ([`super::input_slide`]).
//! Both leave the upright strokes of the panel's side borders where they
//! are: the two layouts they move between have the same side borders.

use super::{bands, View};
use crate::geom::{Point, Rectangle};
use crate::scene::Quad;
use crate::shapes::{self, Side};
use crate::tab_bar;
use std::ops::Range;

/// A panel's grid columns in window pixels.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct PanelColumns {
    /// The pixel columns the grid columns span
    pub left: i32,
    pub right: i32,
    /// The pixel columns of the upright lines down the two border
    /// columns, light or heavy
    borders: [Range<i32>; 2],
}

impl PanelColumns {
    /// Where `view` paints the grid `columns`, its first and last being
    /// the panel's side borders.
    pub(super) fn of(view: &View<'_>, columns: &Range<usize>) -> Self {
        let metrics = view.metrics;
        let (origin_x, _) = grid_origin(view);
        let x_at = |column: usize| origin_x + column as f32 * metrics.cell.width;
        let line = |column: usize| {
            let at = Point::new(x_at(column), 0.0);
            let cell = Rectangle::new(at, metrics.cell);
            let span = |c| shapes::upright_line(c, cell, Side::Left).unwrap_or_default();
            let ((x0, x1), (heavy0, heavy1)) = (span('│'), span('┃'));
            x0.min(heavy0) as i32..x1.max(heavy1) as i32
        };
        Self {
            left: x_at(columns.start).round() as i32,
            right: x_at(columns.end).round() as i32,
            borders: [line(columns.start), line(columns.end.saturating_sub(1))],
        }
    }

    /// Whether the middle of `quad` is in the columns.
    pub(super) fn holds_middle(&self, quad: Quad) -> bool {
        let cx = quad.x.saturating_add_unsigned(quad.w / 2);
        (self.left..self.right).contains(&cx)
    }

    /// Whether `quad` is an upright stroke of one of the side borders,
    /// or a scrollbar on one: taller than wide, within the line.
    pub(super) fn is_border_stroke(&self, quad: Quad) -> bool {
        let span = quad.x..quad.x.saturating_add_unsigned(quad.w);
        let on_line = |line: &Range<i32>| line.start <= span.start && span.end <= line.end;
        quad.h > quad.w && self.borders.iter().any(on_line)
    }
}

/// The window's x of the grid's left edge, and the y of its first row.
pub(super) fn grid_origin(view: &View<'_>) -> (f32, i32) {
    let metrics = view.metrics;
    let bar = tab_bar::height(&metrics);
    let area = crate::geom::Size::new(view.size.width, (view.size.height - bar).max(0.0));
    let origin = metrics.origin(area, view.cols);
    (origin.x, (bar + origin.y) as i32)
}

/// The window's y of the top of grid row `y` in column `x`, a list band
/// holding it stretched or not.
pub(super) fn row_top(view: &View<'_>, x: u16, y: u16) -> i32 {
    let grid = (view.cells, usize::from(view.cols));
    grid_origin(view).1 + bands::row_top(view.bands, view.metrics, grid, x, y)
}
