//! Characters drawn as shapes instead of font glyphs, as quads: box
//! drawing, block elements, braille, the status symbols the UI uses and
//! its icons (the private-use characters of [`aura_ui::icon::Icon`]).
//!
//! Lines and blocks are rectangles, so they become solid quads.
//! Anything with a curve or a slant is drawn once, with tiny-skia, into
//! the atlas and stamped from there like a glyph: once per cell size and
//! per place a cell starts within a pixel, since both change which
//! pixels a curve covers.

// Pixel math on cell sizes and small counts.
#![allow(
    clippy::cast_precision_loss,
    clippy::cast_possible_truncation,
    clippy::cast_possible_wrap,
    clippy::cast_sign_loss
)]

mod cells;
pub(crate) mod icon;
mod outline;
mod pen;
mod popup;
mod sketch;

use crate::geom::Rectangle;
use crate::scene::Quad;
use crate::text::{Atlas, ShapeKey};
use aura_ui::icon::Icon;
use aura_ui::popup::PopupEdge;
use cells::{bars, block, box_edges, double, lines, octant, octant_bits};
use popup::popup_edge;
use sketch::sketch;

pub use outline::Outline;
pub use pen::stamp;
pub use popup::{popup_corner, popup_corner_fill};
pub use tiny_skia::{LineCap, LineJoin};

/// Draw `c` into `cell`; `false` when it isn't one of the built-in shapes
/// and should come from the font.
pub fn draw(
    out: &mut Vec<Quad>,
    atlas: &mut Atlas,
    c: char,
    cell: Rectangle,
    color: [u8; 4],
) -> bool {
    if icon::draw_char(out, atlas, c, cell, color) {
        return true;
    }
    if let Some(edge) = PopupEdge::from_char(c) {
        popup_edge(out, atlas, (edge, c), cell, color);
        return true;
    }
    if let Some(edges) = box_edges(c) {
        lines(out, cell, edges, color);
        return true;
    }
    if let Some(bits) = octant_bits(c) {
        octant(out, bits, cell, color);
        return true;
    }
    match c {
        '═' | '║' | '╔' | '╗' | '╚' | '╝' => double(out, c, cell, color),
        '\u{2580}'..='\u{259F}' => block(out, c, cell, color),
        '‖' => bars(out, cell, color),
        _ if is_sketched(c) => stamp_char(out, atlas, c, cell, color),
        _ => return false,
    }
    true
}

/// Stroke width of a light line at this cell size.
fn light(cell: Rectangle) -> f32 {
    light_stroke(cell.width)
}

/// Stroke width of a light line, such as a panel's border, in cells
/// `cell_width` pixels wide.
pub(crate) fn light_stroke(cell_width: f32) -> f32 {
    (cell_width / 8.0).round().max(1.0)
}

/// Center of the cell on the pixel grid, where strokes of width `t` start.
fn center(cell: Rectangle, t: f32) -> (f32, f32) {
    let x = (cell.x + cell.width / 2.0 - t / 2.0).round();
    let y = (cell.y + cell.height / 2.0 - t / 2.0).round();
    (x, y)
}

/// A side of a cell.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Side {
    Left,
    Right,
}

/// The left and right edges of the line [`draw`] runs down through
/// `cell` for the box-drawing character `c`, when it runs one from top
/// to bottom with nothing branching off it to the `inner` side: where a
/// fill on that side meets the line.
pub fn upright_line(c: char, cell: Rectangle, inner: Side) -> Option<(f32, f32)> {
    let [up, right, down, left] = box_edges(c)?;
    let branch = match inner {
        Side::Left => left,
        Side::Right => right,
    };
    if up == 0 || up != down || branch > 0 {
        return None;
    }
    let width = f32::from(up) * light(cell);
    let (x, _) = center(cell, width);
    Some((x, x + width))
}

/// The top and bottom edges of the line [`draw`] runs across `cell` for
/// the box-drawing character `c`, when it runs one sideways: where
/// something above or below the line meets it.
pub fn horizontal_line(c: char, cell: Rectangle) -> Option<(f32, f32)> {
    let [_, right, _, left] = box_edges(c)?;
    let weight = left.max(right);
    if weight == 0 {
        return None;
    }
    let width = f32::from(weight) * light(cell);
    let (_, y) = center(cell, width);
    Some((y, y + width))
}

fn rect(out: &mut Vec<Quad>, x0: f32, y0: f32, x1: f32, y1: f32, color: [u8; 4]) {
    out.extend(Quad::solid(x0, y0, x1, y1, color));
}

/// How far `at` is past a whole pixel, in 256ths.
pub fn phase(at: f32) -> u8 {
    ((at - at.floor()) * 256.0) as u8
}

/// The first of the private-use characters that stand for a fold chevron
/// part way round from pointing right, `▸`, to pointing down, `▾`: one for
/// each [`CHEVRON_STEP`] degrees, which a chevron turning on a click is
/// drawn as between the two.
const CHEVRON: u32 = 0x10_FE00;
/// Degrees between two of those characters.
const CHEVRON_STEP: f32 = 2.0;

/// The first of the private-use characters that stand for Carbon's fold
/// chevron ([`Icon::FoldClosed`]) turned part way to [`Icon::FoldOpen`],
/// one for each [`CHEVRON_STEP`] degrees, drawn across two cells as the
/// icons are.
const CARBON_CHEVRON: u32 = 0x10_FD00;

/// How a fold chevron is drawn: the thin sketched one the window strokes
/// for `▸` and `▾`, or Carbon's, for a heading that writes the icons.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ChevronFace {
    Sketched,
    Carbon,
}

/// The character of a fold chevron of `face` turned `degrees` from
/// pointing right toward pointing down.
pub fn chevron_in(face: ChevronFace, degrees: f32) -> char {
    let step = (degrees.clamp(0.0, 90.0) / CHEVRON_STEP).round() as u32;
    let (first, fallback) = match face {
        ChevronFace::Sketched => (CHEVRON, '▸'),
        ChevronFace::Carbon => (CARBON_CHEVRON, Icon::FoldClosed.codepoint()),
    };
    char::from_u32(first + step).unwrap_or(fallback)
}

/// How far round from pointing right Carbon's turning chevron `c` is, in
/// degrees, when it is one of [`CARBON_CHEVRON`]'s characters.
pub(crate) fn carbon_turn_degrees(c: char) -> Option<f32> {
    let degrees = u32::from(c).checked_sub(CARBON_CHEVRON)? as f32 * CHEVRON_STEP;
    (degrees <= 90.0).then_some(degrees)
}

/// Whether `symbol` is a fold arrow at rest, whether it points down, and
/// how it is drawn: `▸` and `▾`, or Carbon's fold icons.
pub(crate) fn fold_arrow(symbol: &str) -> Option<(bool, ChevronFace)> {
    let mut chars = symbol.chars();
    let (Some(c), None) = (chars.next(), chars.next()) else {
        return None;
    };
    match c {
        '▸' => Some((false, ChevronFace::Sketched)),
        '▾' => Some((true, ChevronFace::Sketched)),
        _ => match Icon::from_char(c)? {
            Icon::FoldClosed => Some((false, ChevronFace::Carbon)),
            Icon::FoldOpen => Some((true, ChevronFace::Carbon)),
            _ => None,
        },
    }
}

/// Whether `c` is a fold chevron of either face, pointing either way or
/// part way round.
pub(crate) fn is_chevron(c: char) -> bool {
    chevron_degrees(c).is_some()
        || carbon_turn_degrees(c).is_some()
        || fold_arrow(c.encode_utf8(&mut [0; 4])).is_some()
}

/// How far round from pointing right the fold chevron `c` is, in degrees,
/// when it is one: `▸`, `▾`, or one turning between them.
pub(crate) fn chevron_degrees(c: char) -> Option<f32> {
    match c {
        '▸' => Some(0.0),
        '▾' => Some(90.0),
        _ => {
            let degrees = u32::from(c).checked_sub(CHEVRON)? as f32 * CHEVRON_STEP;
            (degrees <= 90.0).then_some(degrees)
        }
    }
}

/// Whether `c` is a shape drawn into the atlas by [`sketch`]: the
/// symbols below, the fold chevron at any angle, and the context ring at
/// its exact share.
fn is_sketched(c: char) -> bool {
    matches!(
        c,
        '╭' | '╮' | '╯' | '╰' | '\u{2800}'
            ..='\u{28FF}'
                | '✓'
                | '✔'
                | '✗'
                | '✘'
                | '✕'
                | '✖'
                | '►'
                | '▶'
                | '◂'
                | '◄'
                | '◀'
                | '▼'
                | '▴'
                | '▲'
                | '◦'
                | '○'
                | '◔'
                | '◕'
                | '●'
                | '◐'
                | '◑'
                | '◒'
                | '◓'
                | '◇'
                | '◆'
                | '◈'
                | '■'
                | '□'
                | '▪'
                | '▫'
                | '▰'
                | '▱'
                | '⊘'
                | '⏱'
                | '⬢'
                | '☐'
                | '☒'
                | '▣'
                | '⋯'
    ) || chevron_degrees(c).is_some()
        || aura_ui_terminal::context_ring_percent(c).is_some()
}

fn stamp_char(out: &mut Vec<Quad>, atlas: &mut Atlas, c: char, cell: Rectangle, color: [u8; 4]) {
    let (left, top) = (cell.x.floor(), cell.y.floor());
    // Room around the cell: strokes are centered on its edges, and the
    // progress ring is two cells wide.
    let margin = (cell.width / 2.0).ceil().max(4.0);
    let local = Rectangle {
        x: margin + (cell.x - left),
        y: margin + (cell.y - top),
        ..cell
    };
    let key = ShapeKey {
        shape: c as u32,
        width: cell.width.to_bits(),
        height: cell.height.to_bits(),
        phase: [phase(cell.x), phase(cell.y)],
    };
    let size = (
        (cell.width * 2.0 + margin * 2.0).ceil() as u32 + 1,
        (cell.height + margin * 2.0).ceil() as u32 + 1,
    );
    let at = ((left - margin) as i32, (top - margin) as i32);
    stamp(out, atlas, key, at, size, color, |pen| {
        sketch(pen, c, local);
    });
}

#[cfg(test)]
mod tests;
