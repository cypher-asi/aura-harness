//! The fold chevron the native chat paints in pixels, beside prose rather
//! than in a row of cells: an inbox message's headline and a plan card.
//!
//! It is the grid's turning chevron ([`shapes::chevron_in`], Carbon's
//! fold icon turned part way), stamped through [`shapes::draw`] as every
//! other fold chevron of the window is, so it turns with the one fold
//! motion (`chat/fold.rs`) instead of jumping between two icons. Carbon's
//! icons are drawn across two cells; the two cells are centred on the
//! chevron's square, a line tall.

use super::block::{Cursor, Pen};
use super::look::Spacing;
use crate::geom::{Point, Rectangle, Size};
use crate::scene::Quad;
use crate::shapes::{self, ChevronFace};

/// Where a block's pixel-drawn fold chevron sits.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct FoldChevron {
    /// The element it belongs to
    pub element: usize,
    /// The top left of its square, a line tall: `x` in the window, as the
    /// block's quads are, `y` from the block's top
    pub at: Point,
}

impl FoldChevron {
    /// The first of the two cells it is drawn across, the block's top at
    /// `top`.
    pub fn cell(self, space: Spacing, top: f32) -> Rectangle {
        let side = space.cell_h;
        let x = self.at.x + side / 2.0 - space.cell_w;
        Rectangle::new(
            Point::new(x, top + self.at.y),
            Size::new(space.cell_w, side),
        )
    }

    /// Both cells it is drawn across, as `[left, top, right, bottom]`, the
    /// block's top at `top`: what a fold leaves out to draw it turning.
    pub fn cells(self, space: Spacing, top: f32) -> [f32; 4] {
        let cell = self.cell(space, top);
        [
            cell.x,
            cell.y,
            cell.x + cell.width * 2.0,
            cell.y + cell.height,
        ]
    }
}

/// How far round a chevron at rest is: pointing down when `open`.
pub const fn rest_degrees(open: bool) -> f32 {
    if open {
        90.0
    } else {
        0.0
    }
}

impl Pen<'_> {
    /// `chevron`, of a block whose top is at `top`, turned `degrees` from
    /// pointing right toward pointing down, in the icon gray, into `out`.
    pub fn fold_chevron(
        &mut self,
        chevron: FoldChevron,
        (top, degrees): (f32, f32),
        out: &mut Vec<Quad>,
    ) {
        let c = shapes::chevron_in(ChevronFace::Carbon, degrees);
        let cell = chevron.cell(self.space, top);
        shapes::draw(out, self.text.atlas_mut(), c, cell, self.colors.muted);
    }
}

impl Cursor<'_, '_> {
    /// The element's fold chevron at rest, pointing down while `open`, in
    /// a square a line tall whose top left is at `at`; kept as the
    /// block's chevron, which a fold of the block turns.
    pub(super) fn chevron(&mut self, at: Point, open: bool) {
        let chevron = FoldChevron {
            element: self.index,
            at,
        };
        let degrees = rest_degrees(open);
        self.pen
            .fold_chevron(chevron, (0.0, degrees), &mut self.out.over);
        self.chevron.get_or_insert(chevron);
    }
}
