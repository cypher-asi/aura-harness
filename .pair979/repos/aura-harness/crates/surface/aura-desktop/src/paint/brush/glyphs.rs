//! Single glyphs: the cursor, symbols that are not plain ASCII, the
//! animated glyphs the desktop retouches, held shimmers and status swipes.

use super::{solid, Brush, Look};
use crate::geom::{rgba, Point, Rectangle, Size};
use crate::scene::{GlyphKind, Layers};
use crate::text::{Align, Family, Shaping};
use crate::zui_paint::cells;
use aura_ui_terminal::animation::{held_spinner_phase, HELD_AURA};
use ratatui::buffer::{Cell, CellDiffOption};
use unicode_width::UnicodeWidthStr;

impl Brush<'_> {
    /// A block over the cell in column `column`, the character `under`
    /// it cut out of the block in the cell's background color.
    pub(in crate::paint) fn cursor(&mut self, out: &mut Layers, column: u16, under: Option<&Cell>) {
        let cell = self.metrics.cell;
        let x = (self.origin + f32::from(column) * cell.width).round();
        let next = (self.origin + f32::from(column + 1) * cell.width).round();
        let block = (x, 0.0, next - x, cell.height);
        solid(&mut out.under, block, self.palette.fg, 0.0);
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
        if under.diff_option != CellDiffOption::Skip {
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
                cells::held(&mut out.under, area, rgba(look.fg), kind);
                self.decorate(out, look, area.x, area.x + area.width);
                return;
            }
            let mut chars = symbol.chars();
            let built_in = match (chars.next(), chars.next()) {
                (Some(c), None) if width == 1 => {
                    // A popup's corner fills its own cell, the curve cut.
                    let ground = (look.bg != self.palette.bg).then(|| rgba(look.bg));
                    let pen = (&mut *self.text, &mut out.under);
                    cells::shape(pen, c, area, (rgba(look.fg), ground))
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
