//! Whether a hover moves text, read from the painted scene itself: every
//! glyph quad (and drawn shape) in a row's pixels, its place, size and
//! atlas cell. A hover may change a row's fill and its glyphs' colour;
//! it may not move, resize or swap a single glyph. Checked at the display
//! scales a real window runs at, where cells and list rows are a
//! fraction of a pixel wide or tall.

use super::support::{cell_of, cell_point};
use super::*;
use crate::geom::Size;
use crate::scene::{Fill, Motion, Quad};

/// The display scales a window runs at: a plain display, the common
/// fractional ones, and a Retina one.
pub(super) const SCALES: [f32; 4] = [1.0, 1.25, 1.5, 2.0];

/// One glyph or drawn shape as painted: where, how big, which atlas cell.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub(super) struct Glyph {
    x: i32,
    y: i32,
    w: u32,
    h: u32,
    u: u32,
    v: u32,
}

impl Glyph {
    /// A still glyph's or shape's; `None` for a fill, or for a spinner,
    /// aura or shimmer, which the window turns on its own every frame.
    fn of(quad: &Quad) -> Option<Self> {
        let still = quad.motion == Motion::Still;
        (still && matches!(quad.fill, Fill::Mask | Fill::Image)).then_some(Self {
            x: quad.x,
            y: quad.y,
            w: quad.w,
            h: quad.h,
            u: quad.u,
            v: quad.v,
        })
    }
}

/// Size the window for `scale` and draw.
pub(super) fn at_scale(stage: &mut Stage, scale: f32) {
    let window = crate::shell::WINDOW;
    stage.shell.resized(
        Size::new(window.width * scale, window.height * scale),
        scale,
    );
    stage.draw();
}

/// A box of pixels: columns `x0..x1`, rows `y0..y1`.
#[derive(Debug, Clone, Copy)]
pub(super) struct Pixels {
    x0: f32,
    x1: f32,
    y0: f32,
    y1: f32,
}

/// The window's pixels of grid columns `cols` on grid rows `rows`, as
/// painted: a row runs from halfway to the row above to halfway to the
/// row under.
pub(super) fn pixels_of(stage: &Stage, cols: (u16, u16), rows: (u16, u16)) -> Pixels {
    let cell = stage.shell.metrics.cell;
    let centre = |row: u16| cell_point(stage, cols.0, row).y;
    let x = |col: u16| cell_point(stage, col, rows.0).x - cell.width / 2.0;
    Pixels {
        x0: x(cols.0),
        x1: x(cols.1),
        y0: (centre(rows.0.saturating_sub(1)) + centre(rows.0)) / 2.0,
        y1: (centre(rows.1 - 1) + centre(rows.1)) / 2.0,
    }
}

/// Whether `quad` has its middle inside `pixels`.
#[allow(clippy::cast_precision_loss)]
fn centred_in(quad: &Quad, pixels: Pixels) -> bool {
    let x = quad.x as f32 + quad.w as f32 / 2.0;
    let y = quad.y as f32 + quad.h as f32 / 2.0;
    (pixels.x0..pixels.x1).contains(&x) && (pixels.y0..pixels.y1).contains(&y)
}

/// Whether `quad` covers any of `pixels`.
#[allow(clippy::cast_precision_loss)]
fn touches(quad: &Quad, pixels: Pixels) -> bool {
    let (x0, y0) = (quad.x as f32, quad.y as f32);
    let (x1, y1) = (x0 + quad.w as f32, y0 + quad.h as f32);
    x0 < pixels.x1 && pixels.x0 < x1 && y0 < pixels.y1 && pixels.y0 < y1
}

/// What a frame painted in `pixels`: its glyphs, those with their middle
/// inside, in order; and its solid fills, those covering any of it.
pub(super) fn painted(stage: &mut Stage, pixels: Pixels) -> (Vec<Glyph>, Vec<Quad>) {
    let scene = stage.shell.frame(stage.now);
    let mut glyphs: Vec<Glyph> = scene
        .quads
        .iter()
        .filter(|quad| centred_in(quad, pixels))
        .filter_map(Glyph::of)
        .collect();
    glyphs.sort_unstable();
    let fills = scene
        .quads
        .iter()
        .filter(|quad| quad.fill == Fill::Solid && touches(quad, pixels))
        .copied()
        .collect();
    (glyphs, fills)
}

/// Where the pointer rests before it comes onto a row.
#[derive(Debug, Clone, Copy)]
pub(super) enum Off<'a> {
    /// `(columns, rows)` from where the row's text starts
    Cells(i32, i32),
    /// In the chat, three rows above the row holding this text (a
    /// drawer's header), which lights nothing in the drawer
    Above(&'a str),
}

/// A row to hover: the text it is found by, how many grid rows and
/// columns from its icon column to check, and where the pointer goes off
/// and on it, in cells from where the text starts.
#[derive(Debug, Clone, Copy)]
pub(super) struct Row<'a> {
    pub(super) needle: &'a str,
    pub(super) rows: u16,
    pub(super) cols: u16,
    pub(super) off: Off<'a>,
    pub(super) on: &'a [(i32, i32)],
}

/// The grid cell `(dx, dy)` from `at`.
fn offset(at: ratatui::layout::Position, (dx, dy): (i32, i32)) -> (u16, u16) {
    let col = u16::try_from(i32::from(at.x) + dx).expect("on screen");
    let row = u16::try_from(i32::from(at.y) + dy).expect("on screen");
    (col, row)
}

/// Assert the pointer on each of `row.on` lights the row and moves none
/// of its glyphs from where they were with the pointer at `row.off`.
pub(super) fn assert_steady(stage: &mut Stage, row: Row<'_>, what: &str) {
    let text = cell_of(stage, row.needle).unwrap_or_else(|| panic!("{what}: {} drawn", row.needle));
    let first = text.x.saturating_sub(3);
    let pixels = pixels_of(
        stage,
        (first, text.x + row.cols),
        (text.y, text.y + row.rows),
    );
    let off = match row.off {
        Off::Cells(dx, dy) => offset(text, (dx, dy)),
        Off::Above(label) => {
            let header = cell_of(stage, label).unwrap_or_else(|| panic!("{what}: {label} drawn"));
            (text.x, header.y.saturating_sub(3))
        }
    };
    for &on in row.on {
        let (col, y) = off;
        stage.shell.pointer_moved(cell_point(stage, col, y));
        stage.draw();
        let (still, rest) = painted(stage, pixels);
        let (col, y) = offset(text, on);
        stage.shell.pointer_moved(cell_point(stage, col, y));
        stage.draw();
        let (lit, fills) = painted(stage, pixels);
        assert!(!still.is_empty(), "{what}: {} is painted", row.needle);
        assert_ne!(
            rest, fills,
            "{what}: the pointer at {on:?} lights {}",
            row.needle
        );
        let gone: Vec<&Glyph> = still.iter().filter(|g| !lit.contains(g)).collect();
        let new: Vec<&Glyph> = lit.iter().filter(|g| !still.contains(g)).collect();
        assert!(
            gone.is_empty() && new.is_empty(),
            "{what}: the pointer at {on:?} on {:?} moved glyphs: {} gone {gone:?}, {} new {new:?}",
            row.needle,
            gone.len(),
            new.len(),
        );
    }
}
