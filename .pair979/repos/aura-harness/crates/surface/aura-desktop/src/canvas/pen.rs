//! The pen every canvas of cells is drawn with in the window: the GRAPH
//! tab's flow (`canvas::Pen`). It turns canvas cells into pixels at the view's pan
//! and zoom, writes text at sizes snapped to half a pixel (bars when
//! zoomed far out), and draws the right-angled stretches of wire, the fold
//! marker and the framed box the canvases share. What the pen drew is
//! then cut to the parts of the canvas no overlay covers ([`clip_into`]).
//!
//! It knows nothing of what it draws: the caller says where, in canvas
//! cells, and in which color.

// Cell coordinates become pixel positions.
#![allow(clippy::cast_precision_loss)]

use crate::geom::{rgba, Color, Point, Rectangle, Size};
use crate::grid::Metrics;
use crate::scene::{Fill, Layers, Quad};
use crate::text::{Align, Face, Label, Shaping, TextSystem};
use crate::zui_paint::{cells, solid};
use ratatui::layout::Rect;
use std::ops::Range;
use unicode_width::{UnicodeWidthChar, UnicodeWidthStr};

/// Below this zoom, text is drawn as bars.
pub(crate) const GREEK_BELOW: f32 = 0.5;

/// Where a canvas is drawn in the window, and how it is looked at.
#[derive(Debug, Clone, Copy)]
pub(crate) struct Placement {
    /// The grid cells it is in
    pub area: Rect,
    /// The grid's top-left corner, in window pixels
    pub origin: Point,
    /// Canvas cell at the area's top left
    pub pan: (f32, f32),
    pub zoom: f32,
    /// The background, which bars of text are mixed toward
    pub bg: Color,
}

/// Draws canvas cells as pixels into `out`.
pub(crate) struct CanvasPen<'b> {
    pub text: &'b mut TextSystem,
    pub metrics: Metrics,
    pub out: &'b mut Layers,
    /// The grid cells the canvas is in
    pub area: Rect,
    /// Pixel of the canvas area's left and top edges
    pub left: f32,
    pub top: f32,
    /// Canvas cell at the area's top left
    pub pan: (f32, f32),
    pub zoom: f32,
    /// Pixels of a canvas cell, across and down
    pub size: (f32, f32),
    bg: Color,
}

impl<'b> CanvasPen<'b> {
    pub(crate) fn new(
        text: &'b mut TextSystem,
        metrics: Metrics,
        out: &'b mut Layers,
        at: Placement,
    ) -> Self {
        let cell = metrics.cell;
        Self {
            text,
            metrics,
            out,
            area: at.area,
            left: at.origin.x + f32::from(at.area.x) * cell.width,
            top: at.origin.y + f32::from(at.area.y) * cell.height,
            pan: at.pan,
            zoom: at.zoom,
            size: (cell.width * at.zoom, cell.height * at.zoom),
            bg: at.bg,
        }
    }
}

impl CanvasPen<'_> {
    /// The pixel column of canvas column `x`, which may be a fraction.
    pub(crate) fn x(&self, x: f32) -> f32 {
        self.left + (x - self.pan.0) * self.size.0
    }

    /// The pixel row of canvas row `y`, which may be a fraction.
    pub(crate) fn y(&self, y: f32) -> f32 {
        self.top + (y - self.pan.1) * self.size.1
    }

    /// Canvas columns and rows on screen, with one to spare each side.
    #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
    pub(crate) fn shown(&self) -> (Range<usize>, Range<usize>) {
        let area = self.area;
        let first = |pan: f32| (pan.floor() - 1.0).max(0.0) as usize;
        let last = |pan: f32, cells: u16| {
            (pan + f32::from(cells) / self.zoom + 1.0).max(0.0).ceil() as usize
        };
        (
            first(self.pan.0)..last(self.pan.0, area.width),
            first(self.pan.1)..last(self.pan.1, area.height),
        )
    }

    /// Width of the lines wires and edges are drawn with, in whole pixels;
    /// the same for the selection's, which only changes colour.
    pub(crate) fn line(&self) -> f32 {
        (self.metrics.font_size * self.zoom / 14.0).round().max(1.0)
    }

    /// Text from canvas point `(x, y)`, the top of a row; in the mono face
    /// a character is a cell wide, as in the terminal. Zoomed far out, a
    /// bar as long as the text.
    pub(crate) fn write(&mut self, text: &str, (x, y): (f32, f32), color: Color, align: Align) {
        let at = Point::new(self.x(x).round(), self.y(y).round());
        if self.zoom < GREEK_BELOW {
            let width = (text.width() as f32 * self.size.0).round();
            let height = (self.size.1 * 0.4).round().max(1.0);
            let left = match align {
                Align::Right => at.x - width,
                _ => at.x,
            };
            let top = at.y + ((self.size.1 - height) / 2.0).round();
            let color = color.mix(self.bg, 0.4);
            solid(&mut self.out.over, (left, top, width, height), color, 0.0);
            return;
        }
        let label = Label {
            text,
            face: Face::mono(false),
            size: (self.metrics.font_size * self.zoom * 2.0).round() / 2.0,
            line_height: self.size.1,
            shaping: Shaping::Advanced,
            align,
            middle: false,
            color: rgba(color),
            on_row: false,
        };
        cells::write(self.text, &mut self.out.over, (&label, at), None);
    }

    /// The fold marker at canvas cell `(x, y)`: the lists' chevron,
    /// pointing right while `folded` and down while open, in a cell
    /// snapped to half a pixel as text sizes are. Zoomed far out, a bar.
    pub(crate) fn fold_marker(&mut self, folded: bool, (x, y): (f32, f32), color: Color) {
        let marker = if folded { '▸' } else { '▾' };
        if self.zoom < GREEK_BELOW {
            return self.write(&marker.to_string(), (x, y), color, Align::Left);
        }
        let cell = self.cell_at(x, y);
        let pen = (&mut *self.text, &mut self.out.over);
        cells::shape(pen, marker, cell, (rgba(color), None));
    }

    /// A one-character mark at canvas cell `(x, y)`, such as a row's
    /// status: the window's own shape for it where there is one (`✓`,
    /// `✗`, `●`), as the grid draws those, else written in the mono face.
    /// Geist Mono has no `✓` or `✗`, so written they would come from
    /// whichever system font has them and look different on each machine.
    /// Zoomed far out, a bar.
    pub(crate) fn mark(&mut self, mark: char, (x, y): (f32, f32), color: Color) {
        if self.zoom >= GREEK_BELOW {
            let cell = self.cell_at(x, y);
            let pen = (&mut *self.text, &mut self.out.over);
            if cells::shape(pen, mark, cell, (rgba(color), None)) {
                return;
            }
        }
        let mut utf8 = [0; 4];
        self.write(mark.encode_utf8(&mut utf8), (x, y), color, Align::Left);
    }

    /// Text from canvas point `(x, y)` that begins with a mark, such as a
    /// card's `⋯ 3 more`: the mark drawn as [`Self::mark`] draws it, the
    /// rest written after it. Geist Mono has no `⋯`, so written whole it
    /// would come from whichever system font has it. Zoomed far out, one
    /// bar as long as the text.
    pub(crate) fn write_marked(&mut self, text: &str, (x, y): (f32, f32), color: Color) {
        let mut chars = text.chars();
        let Some(mark) = chars.next() else {
            return;
        };
        if self.zoom < GREEK_BELOW {
            return self.write(text, (x, y), color, Align::Left);
        }
        self.mark(mark, (x, y), color);
        let width = mark.width().unwrap_or(1) as f32;
        self.write(chars.as_str(), (x + width, y), color, Align::Left);
    }

    /// The pixels of canvas cell `(x, y)`, snapped to half a pixel as
    /// text sizes are.
    fn cell_at(&self, x: f32, y: f32) -> Rectangle {
        let snap = |size: f32| (size * 2.0).round() / 2.0;
        Rectangle::new(
            Point::new(self.x(x).round(), self.y(y).round()),
            Size::new(snap(self.size.0), snap(self.size.1)),
        )
    }

    /// A box from pixel column `left` to `right` and row `top` to
    /// `bottom`: filled with `face`, its border `edge` pixels wide in
    /// `border`.
    pub(crate) fn frame(
        &mut self,
        (left, right): (f32, f32),
        (top, bottom): (f32, f32),
        edge: f32,
        (face, border): (Color, Color),
    ) {
        let out = &mut self.out.under;
        solid(out, (left, top, right - left, bottom - top), face, 0.0);
        solid(out, (left, top, right - left, edge), border, 0.0);
        solid(out, (left, bottom - edge, right - left, edge), border, 0.0);
        solid(out, (left, top, edge, bottom - top), border, 0.0);
        solid(out, (right - edge, top, edge, bottom - top), border, 0.0);
    }

    /// A straight stretch of wire from pixel column `x0` to `x1`, on the
    /// line drawn from pixel row `y`.
    pub(crate) fn run(&mut self, x0: f32, x1: f32, y: f32, width: f32, color: Color) {
        if x1 > x0 {
            let top = y - (width / 2.0).floor();
            let left = x0 - (width / 2.0).floor();
            solid(
                &mut self.out.under,
                (left, top, x1 - x0 + width, width),
                color,
                0.0,
            );
        }
    }

    /// A straight stretch of wire from pixel row `y0` down to `y1`, on
    /// the line drawn from pixel column `x`.
    pub(crate) fn rise(&mut self, x: f32, y0: f32, y1: f32, width: f32, color: Color) {
        if y1 > y0 {
            let left = x - (width / 2.0).floor();
            let top = y0 - (width / 2.0).floor();
            solid(
                &mut self.out.under,
                (left, top, width, y1 - y0 + width),
                color,
                0.0,
            );
        }
    }
}

/// The quads of `drawn` inside the grid cells of `clip`, the grid's
/// top-left corner at `origin`, added to `out`.
#[allow(clippy::cast_possible_truncation)]
pub(crate) fn clip_into(
    drawn: &Layers,
    clip: &[Rect],
    (metrics, origin): (Metrics, Point),
    out: &mut Layers,
) {
    let cell = metrics.cell;
    let edge = |at: f32, cells: u16, size: f32| (at + f32::from(cells) * size).round() as i32;
    let clip: Vec<[i32; 4]> = clip
        .iter()
        .map(|rect| {
            [
                edge(origin.x, rect.x, cell.width),
                edge(origin.y, rect.y, cell.height),
                edge(origin.x, rect.right(), cell.width),
                edge(origin.y, rect.bottom(), cell.height),
            ]
        })
        .collect();
    for (quads, into) in [(&drawn.under, &mut out.under), (&drawn.over, &mut out.over)] {
        for quad in quads {
            into.extend(clip.iter().filter_map(|rect| clipped(quad, *rect)));
        }
    }
}

/// The part of `quad` inside `[left, top, right, bottom]`.
#[allow(clippy::cast_sign_loss, clippy::cast_possible_wrap)]
pub(crate) fn clipped(quad: &Quad, [left, top, right, bottom]: [i32; 4]) -> Option<Quad> {
    let x0 = quad.x.max(left);
    let y0 = quad.y.max(top);
    let x1 = (quad.x + quad.w as i32).min(right);
    let y1 = (quad.y + quad.h as i32).min(bottom);
    if x1 <= x0 || y1 <= y0 {
        return None;
    }
    let mut part = *quad;
    (part.x, part.y) = (x0, y0);
    (part.w, part.h) = ((x1 - x0) as u32, (y1 - y0) as u32);
    if quad.fill != Fill::Solid {
        part.u += (x0 - quad.x) as u32;
        part.v += (y0 - quad.y) as u32;
    }
    Some(part)
}

/// `text` in at most `width` columns, cut short with `…`.
pub(crate) fn fit(text: &str, width: usize) -> String {
    if text.width() <= width {
        return text.to_string();
    }
    let mut out = String::new();
    let mut used = 0;
    for c in text.chars() {
        let w = c.width().unwrap_or(0);
        if used + w + 1 > width {
            break;
        }
        out.push(c);
        used += w;
    }
    if width > 0 {
        out.push('…');
    }
    out
}
