//! The window's glyphs: shapes the window draws itself rather than from
//! the icon font, by the names zui nodes give them, and the outline and
//! cross every boxed piece of the window draws with.
//!
//! A glyph's node is laid out at the glyph's own square, on whole
//! pixels, and drawn with the window's stroke width.

use crate::geom::{rgba, Color, Point, Rectangle};
use crate::scene::{fill, Quad};
use crate::shapes::{self, LineCap, LineJoin, Outline};
use crate::text::{ShapeKey, TextSystem};

/// The minimize box's glyph: a stroke along the bottom of its square,
/// one stroke up.
pub const MINIMIZE: &str = "aura.window.minimize";
/// The maximize box's glyph: its square outlined.
pub const MAXIMIZE: &str = "aura.window.maximize";
/// The overview box's glyph: two by two outlined squares filling its
/// square.
pub const OVERVIEW: &str = "aura.overview";
/// The close box's glyph: an `×` corner to corner of its square.
pub const CLOSE: &str = "aura.close";

/// The panels' close box cross among the shapes in the atlas: past the
/// last character.
const CROSS: u32 = 0x0011_0000;

/// Draw glyph `name` in its square `rect`, in `ink`, strokes `line`
/// thick. A name that is no glyph draws nothing.
pub fn draw(
    (text, out): (&mut TextSystem, &mut Vec<Quad>),
    name: &str,
    rect: Rectangle,
    (ink, line): (Color, f32),
) {
    match name {
        CLOSE => {
            let middle = Point::new(rect.x + rect.width / 2.0, rect.y + rect.height / 2.0);
            cross(text, out, middle, (rect.width / 2.0, line), ink);
        }
        MINIMIZE => fill(
            out,
            rect.x,
            rect.y + rect.height - 2.0 * line,
            rect.width,
            line,
            ink,
        ),
        MAXIMIZE => outline(out, rect, ink, line),
        OVERVIEW => grid(out, rect, (ink, line)),
        _ => {}
    }
}

/// The room between the overview glyph's squares, for strokes `line`
/// thick.
pub fn grid_gap(line: f32) -> f32 {
    (2.0 * line).max(2.0)
}

/// Two by two outlined squares filling `rect`, [`grid_gap`] apart.
fn grid(out: &mut Vec<Quad>, rect: Rectangle, (ink, line): (Color, f32)) {
    let gap = grid_gap(line);
    let side = (rect.width - gap) / 2.0;
    for (col, row) in [(0.0, 0.0), (1.0, 0.0), (0.0, 1.0), (1.0, 1.0)] {
        let square = Rectangle {
            x: rect.x + col * (side + gap),
            y: rect.y + row * (side + gap),
            width: side,
            height: side,
        };
        outline(out, square, ink, line);
    }
}

/// A box outline `line` pixels thick, on whole pixels inside `rect`.
pub fn outline(out: &mut Vec<Quad>, rect: Rectangle, color: Color, line: f32) {
    outline_sides(out, (rect, zui::style::Sides::ALL), color, line);
}

/// The `sides` of [`outline`]: a rule is one of them.
pub fn outline_sides(
    out: &mut Vec<Quad>,
    (rect, sides): (Rectangle, zui::style::Sides),
    color: Color,
    line: f32,
) {
    let (x, y, w, h) = (rect.x, rect.y, rect.width, rect.height);
    if sides.top {
        fill(out, x, y, w, line, color);
    }
    if sides.bottom {
        fill(out, x, y + h - line, w, line, color);
    }
    if sides.left {
        fill(out, x, y, line, h, color);
    }
    if sides.right {
        fill(out, x + w - line, y, line, h, color);
    }
}

/// An `×` centered on `middle`, `arm` pixels to each end, strokes `line`
/// pixels thick: two strokes corner to corner. One drawing serves every
/// place with the same offset from whole pixels.
#[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
pub fn cross(
    text: &mut TextSystem,
    out: &mut Vec<Quad>,
    middle: Point,
    size: (f32, f32),
    ink: Color,
) {
    let (arm, line) = size;
    let width = line * 1.25;
    let reach = 2.0 * arm;
    let pad = width.ceil() + 1.0;
    let corner = Point::new(middle.x - arm - pad, middle.y - arm - pad);
    let (left, top) = (corner.x.floor(), corner.y.floor());
    let (dx, dy) = (corner.x - left, corner.y - top);
    let key = ShapeKey {
        shape: CROSS,
        width: arm.to_bits(),
        height: line.to_bits(),
        phase: [shapes::phase(corner.x), shapes::phase(corner.y)],
    };
    let side = (reach + 2.0 * pad).ceil() as u32 + 1;
    let atlas = text.atlas_mut();
    shapes::stamp(
        out,
        atlas,
        key,
        (left as i32, top as i32),
        (side, side),
        rgba(ink),
        |pen| {
            let (near, far) = (pad, pad + reach);
            for (from, to) in [(near, far), (far, near)] {
                let stroke = Outline::line(
                    Point::new(near + dx, from + dy),
                    Point::new(far + dx, to + dy),
                );
                pen.stroke(stroke, width, LineCap::Butt, LineJoin::Miter);
            }
        },
    );
}
