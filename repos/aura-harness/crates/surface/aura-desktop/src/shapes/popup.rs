//! A popup card's edge: one border [`BORDER_WIDTH`] light lines thick,
//! flush with the outer sides of the card's border cells, its four outer
//! corners rounded to [`CORNER_RADIUS`] light lines. A side is a solid
//! bar. A corner is stamped from the atlas, as anything curved is: its
//! border ([`popup_edge`]) and, under it, the card's fill cut to the same
//! curve ([`popup_corner_fill`]), which the brush paints in place of the
//! corner cell's square background, so nothing of the fill shows outside
//! the curve.

use super::outline::Outline;
use super::pen::{stamp, Pen};
use super::{light, rect};
use crate::geom::{Point, Rectangle};
use crate::scene::Quad;
use crate::text::{Atlas, ShapeKey};
use aura_ui::popup::{PopupEdge, BORDER_WIDTH, CORNER_RADIUS};
use tiny_skia::{LineCap, LineJoin};

#[cfg(test)]
mod tests;

/// Set on the shape key of a corner's fill, so it is kept apart from its
/// border: above every codepoint and the tab bar's cross.
const FILL_SHAPE: u32 = 0x0020_0000;

/// Pixels of room the atlas keeps around a corner's cell.
const ROOM: f32 = 2.0;

/// The popup edge `c` stands for, when it is one of the card's corners.
pub fn popup_corner(c: char) -> Option<PopupEdge> {
    PopupEdge::from_char(c).filter(|edge| edge.is_corner())
}

/// A popup card's edge in `cell`, in `color`: a bar along each outer
/// side its border runs along, rounded where two meet.
pub(super) fn popup_edge(
    out: &mut Vec<Quad>,
    atlas: &mut Atlas,
    (edge, c): (PopupEdge, char),
    cell: Rectangle,
    color: [u8; 4],
) {
    if edge.is_corner() {
        let (t, r) = widths(cell);
        stamp_corner(out, atlas, (c, u32::from(c)), cell, color, |pen, frame| {
            // The border's middle, half its width in from the outer sides.
            let half = t / 2.0;
            let mut line = Outline::new();
            line.move_to(frame.at(frame.size.0, half));
            line.arc_to(
                frame.at(half, half),
                frame.at(half, frame.size.1),
                (r - half).max(0.0),
            );
            line.line_to(frame.at(half, frame.size.1));
            pen.stroke(line, t, LineCap::Butt, LineJoin::Miter);
        });
        return;
    }
    let t = BORDER_WIDTH * light(cell);
    let Rectangle {
        x,
        y,
        width: w,
        height: h,
    } = cell;
    let sides = edge.sides();
    if sides.top {
        rect(out, x, y, x + w, y + t, color);
    }
    if sides.bottom {
        rect(out, x, y + h - t, x + w, y + h, color);
    }
    if sides.left {
        rect(out, x, y, x + t, y + h, color);
    }
    if sides.right {
        rect(out, x + w - t, y, x + w, y + h, color);
    }
}

/// The card's fill in a popup corner's `cell`, in `color`, cut to the
/// corner's curve; `false` when `c` is no popup corner. It runs a pixel
/// on past the cell's inner sides, over the card's own fill there, so no
/// seam shows where it meets the next cell's.
pub fn popup_corner_fill(
    out: &mut Vec<Quad>,
    atlas: &mut Atlas,
    c: char,
    cell: Rectangle,
    color: [u8; 4],
) -> bool {
    if popup_corner(c).is_none() {
        return false;
    }
    let (_, r) = widths(cell);
    let shape = FILL_SHAPE | u32::from(c);
    stamp_corner(out, atlas, (c, shape), cell, color, |pen, frame| {
        let (w, h) = (frame.size.0 + 1.0, frame.size.1 + 1.0);
        let mut area = Outline::new();
        area.move_to(frame.at(0.0, r));
        area.arc_to(frame.at(0.0, 0.0), frame.at(w, 0.0), r);
        area.line_to(frame.at(w, 0.0));
        area.line_to(frame.at(w, h));
        area.line_to(frame.at(0.0, h));
        area.close();
        pen.fill(area);
    });
    true
}

/// The border's width and the corners' radius in `cell`, in pixels.
fn widths(cell: Rectangle) -> (f32, f32) {
    let line = light(cell);
    (BORDER_WIDTH * line, CORNER_RADIUS * line)
}

/// A corner cell as the pen sees it: `u` runs from the card's outer side
/// along its top or bottom, `v` from its outer side along its left or
/// right, so one drawing serves all four corners.
#[derive(Clone, Copy)]
struct CornerFrame {
    /// The cell's corner on the card's outside, in the pen's pixels
    corner: Point,
    /// Which way `u` and `v` run in the pen's pixels
    signs: (f32, f32),
    /// The cell's width and height
    size: (f32, f32),
}

impl CornerFrame {
    fn at(self, u: f32, v: f32) -> Point {
        Point::new(
            self.corner.x + self.signs.0 * u,
            self.corner.y + self.signs.1 * v,
        )
    }
}

/// Stamp the corner `c`'s drawing, kept in the atlas as `shape`, over
/// `cell` snapped to whole pixels, so it meets the bars and backgrounds
/// beside it without a seam.
fn stamp_corner(
    out: &mut Vec<Quad>,
    atlas: &mut Atlas,
    (c, shape): (char, u32),
    cell: Rectangle,
    color: [u8; 4],
    draw: impl FnOnce(&mut Pen, CornerFrame),
) {
    let Some(edge) = popup_corner(c) else {
        return;
    };
    let (left, top) = (cell.x.round(), cell.y.round());
    let width = (cell.x + cell.width).round() - left;
    let height = (cell.y + cell.height).round() - top;
    let sides = edge.sides();
    let frame = CornerFrame {
        corner: Point::new(
            ROOM + if sides.left { 0.0 } else { width },
            ROOM + if sides.top { 0.0 } else { height },
        ),
        signs: (
            if sides.left { 1.0 } else { -1.0 },
            if sides.top { 1.0 } else { -1.0 },
        ),
        size: (width, height),
    };
    let key = ShapeKey {
        shape,
        width: width.to_bits(),
        height: height.to_bits(),
        phase: [0, 0],
    };
    #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
    let size = (
        (width + 2.0 * ROOM).ceil() as u32,
        (height + 2.0 * ROOM).ceil() as u32,
    );
    #[allow(clippy::cast_possible_truncation)]
    let at = ((left - ROOM) as i32, (top - ROOM) as i32);
    stamp(out, atlas, key, at, size, color, |pen| draw(pen, frame));
}
