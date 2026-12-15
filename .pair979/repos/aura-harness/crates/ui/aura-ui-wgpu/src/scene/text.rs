//! Text and icons as glyph instances.

use super::{Builder, Instance, Kind};
use crate::icons;
use zui::component::Run;
use zui::style::{Family, TextAlign, TextStyle, Weight};
use zui::{Color, Rect};

/// A piece of a line: its text, colour and the colour behind it.
pub(super) struct Piece<'a> {
    text: &'a str,
    color: Color,
    backdrop: Option<Color>,
}

impl<'a> Piece<'a> {
    pub(super) const fn plain(text: &'a str, color: Color) -> Self {
        Self {
            text,
            color,
            backdrop: None,
        }
    }

    /// `run`, in `color` unless it has its own.
    pub(super) fn of(run: &'a Run, color: Color) -> Self {
        Self {
            text: &run.text,
            color: run.color.unwrap_or(color),
            backdrop: run.backdrop,
        }
    }
}

impl Builder<'_> {
    /// `pieces` one after another on one line, centred down `rect` and
    /// placed across it by `align`.
    pub(super) fn runs(
        &mut self,
        rect: Rect,
        pieces: &[Piece<'_>],
        style: &TextStyle,
        align: TextAlign,
    ) {
        let px = self.scale * self.transform().scale;
        let lines: Vec<_> = pieces
            .iter()
            .map(|piece| self.fonts.shape(piece.text, style, px))
            .collect();
        let total: f32 = lines.iter().map(|line| line.width).sum();
        let at = self.to_pixels(rect);
        let tall = style.size * style.line * px;
        let top = (at.y + (at.h - tall) / 2.0).round();
        let mut x = match align {
            TextAlign::Start => at.x,
            TextAlign::Center => at.x + (at.w - total) / 2.0,
            TextAlign::End => at.right() - total,
        };
        for (piece, line) in pieces.iter().zip(&lines) {
            if let Some(backdrop) = piece.backdrop {
                let behind = Rect::new(x, top, line.width, tall);
                let color = self.faded(backdrop);
                self.push_box(behind, color, ([0; 4], 0.0), 0.0);
            }
            let color = self.faded(piece.color);
            for glyph in &line.glyphs {
                let placed = glyph.physical((x, top + line.baseline), 1.0);
                self.glyph(&placed, color);
            }
            x += line.width;
        }
    }

    fn glyph(&mut self, placed: &cosmic_text::PhysicalGlyph, color: [u8; 4]) {
        let Some(slot) = self.atlas.glyph(self.fonts, placed.cache_key) else {
            return;
        };
        let (w, h) = (super::pixels(slot.width), super::pixels(slot.height));
        let x = to_f32(placed.x + slot.left);
        let y = to_f32(placed.y - slot.top);
        self.push(Instance {
            rect: [x, y, w, h],
            uv: [super::pixels(slot.x), super::pixels(slot.y), w, h],
            color,
            border_color: [0; 4],
            radius: 0.0,
            border: 0.0,
            kind: Kind::Glyph,
        });
    }

    /// An icon by name: a text glyph for it, centred in `rect`.
    pub(super) fn icon(&mut self, rect: Rect, name: &str, color: Color) {
        let style = TextStyle {
            size: rect.h * 0.8,
            line: 1.25,
            family: Family::Sans,
            weight: Weight::Regular,
            caps: false,
        };
        let text = icons::glyph(name);
        self.runs(
            rect,
            &[Piece::plain(text, color)],
            &style,
            TextAlign::Center,
        );
    }
}

/// A glyph's pixel position as a coordinate; screens are far below
/// f32's exact integer range.
#[allow(clippy::cast_precision_loss)]
const fn to_f32(value: i32) -> f32 {
    value as f32
}
