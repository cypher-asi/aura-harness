//! An edge's route: right angles only, from its source's out-port on the
//! right border, across the gutter, to its target's left border. Both
//! front ends draw the same route, so the terminal's box characters and
//! the window's lines show the same picture.
//!
//! One geometry serves whole cells and fractions: [`corners`] routes
//! between [`Frame`]s, which may sit between cells while a card is
//! dragged in the window, and [`route`] is it on whole cells.

use super::view::{CanvasRect, NODE_H, NODE_W};

/// A route: the corners it turns at, in order. Each pair of neighbours
/// is a straight segment, across or down.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Route {
    pub points: Vec<(u16, u16)>,
}

impl Route {
    /// Every canvas cell the route passes through, corners once each.
    pub fn cells(&self) -> impl Iterator<Item = (u16, u16)> + '_ {
        let first = self.points.first().copied();
        first.into_iter().chain(
            self.points
                .windows(2)
                .flat_map(|pair| segment(pair[0], pair[1]).skip(1)),
        )
    }

    /// The cell the route ends on, next to its target.
    #[must_use]
    pub fn end(&self) -> Option<(u16, u16)> {
        self.points.last().copied()
    }
}

/// The cells from `a` to `b`, both included, along a straight line.
fn segment(a: (u16, u16), b: (u16, u16)) -> impl Iterator<Item = (u16, u16)> {
    let steps = a.0.abs_diff(b.0).max(a.1.abs_diff(b.1));
    let step = |from: u16, to: u16, i: u16| {
        if to >= from {
            from + i.min(to - from)
        } else {
            from - i.min(from - to)
        }
    };
    (0..=steps).map(move |i| (step(a.0, b.0, i), step(a.1, b.1, i)))
}

/// A rectangle on the canvas in canvas cells, which may be fractions: a
/// node's card while it is dragged.
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct Frame {
    pub x: f32,
    pub y: f32,
    pub width: f32,
    pub height: f32,
}

impl Frame {
    /// A node's card, its top-left corner at `at`.
    #[must_use]
    pub fn node(at: (f32, f32)) -> Self {
        Self {
            x: at.0,
            y: at.1,
            width: f32::from(NODE_W),
            height: f32::from(NODE_H),
        }
    }

    #[must_use]
    pub fn right(&self) -> f32 {
        self.x + self.width
    }

    #[must_use]
    pub fn bottom(&self) -> f32 {
        self.y + self.height
    }
}

impl From<CanvasRect> for Frame {
    fn from(rect: CanvasRect) -> Self {
        Self {
            x: f32::from(rect.x),
            y: f32::from(rect.y),
            width: f32::from(rect.width),
            height: f32::from(rect.height),
        }
    }
}

/// Half of `cells`, as whole cells halve: `floor(cells / 2)` at a whole
/// number, sliding evenly to the next half in between, so a route's
/// bend glides with a card dragged by fractions of a cell.
#[must_use]
pub fn half_cells(cells: f32) -> f32 {
    let whole = cells.floor();
    let low = (whole / 2.0).floor();
    let high = ((whole + 1.0) / 2.0).floor();
    low + (high - low) * (cells - whole)
}

/// The corners of the route from card `from` to card `to`, in canvas
/// cells that may be fractions; at whole cells they are [`route`]'s.
///
/// It leaves `from`'s right border at its middle row and enters `to`'s
/// left border at its middle row, turning in the gutter between them. A
/// target left of its source is reached round the source's right side,
/// along the row half a gutter above the higher of the two.
#[must_use]
pub fn corners(from: Frame, to: Frame) -> Vec<(f32, f32)> {
    let start = (from.right(), from.y + half_cells(from.height));
    let end = ((to.x - 1.0).max(0.0), to.y + half_cells(to.height));
    let mut points = if end.0 >= start.0 + 2.0 {
        let mid = start.0 + half_cells(end.0 - start.0);
        vec![start, (mid, start.1), (mid, end.1), end]
    } else {
        let out = start.0 + 1.0;
        let back = (end.0 - 1.0).max(0.0);
        let above = (from.y.min(to.y) - 2.0).max(0.0);
        vec![
            start,
            (out, start.1),
            (out, above),
            (back, above),
            (back, end.1),
            end,
        ]
    };
    points.dedup();
    points
}

/// The route from node `from` to node `to`: [`corners`] on whole cells.
#[must_use]
pub fn route(from: CanvasRect, to: CanvasRect) -> Route {
    let mut points: Vec<(u16, u16)> = corners(from.into(), to.into())
        .into_iter()
        .map(|(x, y)| (whole_cell(x), whole_cell(y)))
        .collect();
    points.dedup();
    Route { points }
}

/// `value`, a whole number of cells from whole rectangles, as a cell.
#[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
fn whole_cell(value: f32) -> u16 {
    value.round().clamp(0.0, f32::from(u16::MAX)) as u16
}
