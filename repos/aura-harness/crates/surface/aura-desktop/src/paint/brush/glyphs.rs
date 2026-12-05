//! Single glyphs: the cursor, symbols that are not plain ASCII, the
//! animated glyphs the desktop retouches, held shimmers and status swipes.

use super::{Brush, Look};
use crate::geom::{rgba, Point, Rectangle, Size};
use crate::scene::{fill, CellPx, GlyphKind, Layers, Motion, Quad};
use crate::shapes;
use crate::text::{Align, Family, Shaping};
use aura_ui_terminal::animation::{held_spinner_phase, HELD_AURA};
use ratatui::buffer::Cell;
use unicode_width::UnicodeWidthStr;

impl Brush<'_> {
    /// A block over the cell in column `column`, the character `under`
    /// it cut out of the block in the cell's background color.
    pub(in crate::paint) fn cursor(&mut self, out: &mut Layers, column: u16, under: Option<&Cell>) {
        let cell = self.metrics.cell;
        let x = (self.origin + f32::from(column) * cell.width).round();
        let next = (self.origin + f32::from(column + 1) * cell.width).round();
        fill(
            &mut out.under,
            x,
            0.0,
            next - x,
            cell.height,
            self.palette.fg,
        );
        let Some(under) = under else {
            return;
        };
        let look = Look::of(under, self.palette);
        let cut = Look {
            fg: look.bg,
            bg: self.palette.fg,
            underline: None,
            strike: false,
            ..look
        };
        if !under.skip {
            self.symbol(out, under.symbol(), x, &cut);
        }
    }

    /// One symbol that is not plain ASCII, in the cells from `x`.
    pub(in crate::paint) fn symbol(&mut self, out: &mut Layers, symbol: &str, x: f32, look: &Look) {
        let cell = self.metrics.cell;
        let width = symbol.width().max(1);
        let area = Rectangle::new(
            Point::new(x, 0.0),
            Size::new(cell.width * width as f32, cell.height),
        );
        if !look.hidden {
            if let Some(kind) = held_kind(symbol) {
                if let Some(quad) = held_quad(area, rgba(look.fg), kind) {
                    out.under.push(quad);
                }
                self.decorate(out, look, area.x, area.x + area.width);
                return;
            }
            let mut chars = symbol.chars();
            let built_in = match (chars.next(), chars.next()) {
                (Some(c), None) if width == 1 => {
                    let atlas = self.text.atlas_mut();
                    // A popup's corner fills its own cell, the curve cut.
                    if look.bg != self.palette.bg {
                        shapes::popup_corner_fill(&mut out.under, atlas, c, area, rgba(look.bg));
                    }
                    shapes::draw(&mut out.under, atlas, c, area, rgba(look.fg))
                }
                _ => false,
            };
            if !built_in && !symbol.trim().is_empty() {
                let face = (
                    look.face(Family::Mono),
                    self.metrics.font_size,
                    Shaping::Advanced,
                );
                let at = Point::new(area.center_x(), 0.0);
                self.write(out, symbol, at, look, face, Align::Center);
            }
        }
        self.decorate(out, look, area.x, area.x + area.width);
    }

    /// The two lines of a status swipe, in the row's own coordinates:
    /// `from` leaving through the top, `to` coming in from the bottom.
    /// The caller clips them to the row.
    pub(in crate::paint) fn slide_line(
        &mut self,
        out: &mut Layers,
        cells: &[Cell],
        slide: &aura_ui_terminal::TextSlide,
    ) {
        let Some(cell) = cells.get(usize::from(slide.x)) else {
            return;
        };
        let look = Look::of(cell, self.palette);
        let x = self.x_at(usize::from(slide.x));
        let height = self.metrics.cell.height;
        let face = (
            look.face(Family::Sans),
            self.metrics.font_size,
            Shaping::Advanced,
        );
        self.run(
            out,
            &slide.from,
            Point::new(x, -height * slide.t),
            &look,
            face,
        );
        self.run(
            out,
            &slide.to,
            Point::new(x, height * (1.0 - slide.t)),
            &look,
            face,
        );
    }
}

/// Where `col` sits in a run of held-shimmer cells: its index and the
/// run's length. Column offsets stand for character indexes; the labels
/// that shimmer are one column wide per character.
pub(super) fn sweep_span(looks: &[Look], col: usize) -> Option<(u16, u16)> {
    if !looks.get(col)?.sweep {
        return None;
    }
    let mut start = col;
    while start > 0 && looks[start - 1].sweep {
        start -= 1;
    }
    let mut end = col + 1;
    while end < looks.len() && looks[end].sweep {
        end += 1;
    }
    Some((
        u16::try_from(col - start).unwrap_or(u16::MAX),
        u16::try_from(end - start).unwrap_or(u16::MAX),
    ))
}

/// Mark the glyphs of `text` as one shimmer. A space has no quad.
pub(super) fn tag_shimmer(quads: &mut [Quad], text: &str, index: u16, len: u16, look: &Look) {
    let base = rgba(look.fg);
    let hi = rgba(look.hi);
    let mut n = 0;
    for (i, ch) in text.chars().enumerate() {
        if ch.is_whitespace() {
            continue;
        }
        let Some(quad) = quads.get_mut(n) else {
            break;
        };
        quad.motion = Motion::Shimmer {
            index: index.saturating_add(u16::try_from(i).unwrap_or(u16::MAX)),
            len,
            base,
            hi,
        };
        n += 1;
    }
}

/// The animated glyph `symbol` stands for, when the desktop retouches it.
fn held_kind(symbol: &str) -> Option<GlyphKind> {
    let mut chars = symbol.chars();
    let (Some(c), None) = (chars.next(), chars.next()) else {
        return None;
    };
    if let Some(phase) = held_spinner_phase(c) {
        return Some(GlyphKind::Spinner(u8::try_from(phase).unwrap_or(0)));
    }
    HELD_AURA
        .iter()
        .position(|&held| held == c)
        .map(|slot| GlyphKind::Aura(u8::try_from(slot).unwrap_or(0)))
}

/// A cell-sized stand-in for an animated glyph. Invisible until the frame
/// stamps the current frame into it. The ink is kept on the motion.
fn held_quad(area: Rectangle, color: [u8; 4], kind: GlyphKind) -> Option<Quad> {
    let mut quad = Quad::solid(
        area.x,
        area.y,
        area.x + area.width,
        area.y + area.height,
        [color[0], color[1], color[2], 255],
    )?;
    quad.color = [0, 0, 0, 0];
    quad.motion = Motion::Glyph {
        kind,
        cell: CellPx::of(area),
        color,
        clip: None,
    };
    Some(quad)
}
