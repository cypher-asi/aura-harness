//! An edge's route: right angles only, from its source's out-port on the
//! right border, across the gutter, to its target's left border. Both
//! front ends draw the same route, so the terminal's box characters and
//! the window's lines show the same picture.

use super::view::CanvasRect;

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

/// The route from node `from` to node `to`.
///
/// It leaves `from`'s right border at its middle row and enters `to`'s
/// left border at its middle row, turning in the gutter between them. A
/// target left of its source is reached round the source's right side,
/// along the row half a gutter above the higher of the two.
#[must_use]
pub fn route(from: CanvasRect, to: CanvasRect) -> Route {
    let start = (from.right(), from.y + from.height / 2);
    let end = (to.x.saturating_sub(1), to.y + to.height / 2);
    let points = if end.0 >= start.0 + 2 {
        let mid = start.0 + (end.0 - start.0) / 2;
        vec![start, (mid, start.1), (mid, end.1), end]
    } else {
        let out = start.0 + 1;
        let back = end.0.saturating_sub(1);
        let above = from.y.min(to.y).saturating_sub(2);
        vec![
            start,
            (out, start.1),
            (out, above),
            (back, above),
            (back, end.1),
            end,
        ]
    };
    let mut route = Route { points };
    route.points.dedup();
    route
}
