//! A plan card in the native chat ([`Element::PlanCard`]): a rounded
//! card across the chat's column, a shade lighter than the chat, with its
//! label small and muted on top, the plan's title under it in larger
//! regular text, and Carbon's chevron centred on its right. While the plan
//! is written the label's glyphs carry the working line's shimmer
//! ([`Motion::Shimmer`]), which `paint/motion.rs` sweeps each frame. The
//! whole card is one spot ([`SpotKind::Plan`]) a click opens; under the
//! pointer the painter lays the hover fill over its fill
//! ([`light_card`]).
//!
//! [`Element::PlanCard`]: aura_ui_terminal::view::chat::Element::PlanCard

use super::block::Cursor;
use super::hits::{Spot, SpotKind};
use super::look::{plain, ChatColors, SANS};
use crate::geom::{Point, Rectangle, Size};
use crate::scene::{Motion, Quad};
use crate::text::RichMetrics;
use aura_ui::icon::Icon;
use aura_ui_terminal::components::PlanCard;

#[cfg(test)]
mod tests;

/// Cells from the card's sides to its text and its chevron.
const INSET: f32 = 2.0;

/// The label's and the title's sizes against prose's.
const LABEL_SCALE: f32 = 0.85;
const TITLE_SCALE: f32 = 1.2;

/// The corner radius of the card's border, and of its fill a pixel in.
pub(super) const CARD_RADIUS: u8 = 8;

impl Cursor<'_, '_> {
    /// A plan card, its label and title, and its chevron.
    pub(super) fn plan_card(&mut self, card: &PlanCard) {
        let (space, colors) = (self.pen.space, self.pen.colors);
        let pad = space.cell_w * INSET;
        let (left, width) = (self.pen.left, self.pen.width);
        let side = space.cell_h;
        self.y += space.line / 2.0;
        let top = self.y;
        let text_width = (width - 3.0 * pad - side).max(space.cell_w);
        let label = [plain(card.label(), SANS, colors.muted)];
        let label = self.lay(0, &label, metrics(space.prose * LABEL_SCALE, text_width));
        let title = [plain(&card.title, SANS, colors.text)];
        let title = self.lay(1, &title, metrics(space.prose * TITLE_SCALE, text_width));
        let pad_y = space.line * 0.6;
        let bottom = top + pad_y + label.height + space.line * 0.2 + title.height + pad_y;
        let right = left + width;
        self.out.under.extend(card_quads(
            [left, top, right, bottom],
            colors.faint,
            colors.surface,
        ));
        let first = self.out.over.len();
        let at = Point::new(left + pad, top + pad_y);
        self.pen.text.write_rich(&mut self.out.over, &label, at);
        if card.is_creating() {
            shimmer(&mut self.out.over[first..], card.label(), colors);
        }
        let at = Point::new(left + pad, at.y + label.height + space.line * 0.2);
        self.pen.text.write_rich(&mut self.out.over, &title, at);
        self.chevron(Point::new(right - pad - side, (top + bottom - side) / 2.0));
        self.spots.push(Spot {
            rect: [left, top, right, bottom],
            kind: SpotKind::Plan,
        });
        self.y = bottom + space.line / 2.0;
    }

    /// The card's chevron, in a square a line tall, its top left at `at`.
    fn chevron(&mut self, at: Point) {
        let side = self.pen.space.cell_h;
        let cell = Rectangle::new(at, Size::new(self.pen.space.cell_w, side));
        let size = crate::shapes::icon::cell_size(cell);
        crate::shapes::icon::icon_in(
            &mut self.out.over,
            self.pen.text.atlas_mut(),
            Icon::Submenu,
            Rectangle::new(at, Size::new(side, side)),
            size,
            self.pen.colors.muted,
        );
    }
}

/// Text of `size` pixels wrapped to `width`.
fn metrics(size: f32, width: f32) -> RichMetrics {
    RichMetrics {
        size: size.round(),
        line_height: (size * 1.4).round(),
        width,
    }
}

/// The card at `rect` (left, top, right, bottom): its rounded border in
/// `border`, then its fill a pixel in.
pub(super) fn card_quads(rect: [f32; 4], border: [u8; 4], fill: [u8; 4]) -> Vec<Quad> {
    let [x0, y0, x1, y1] = rect;
    let edge = Quad::solid(x0, y0, x1, y1, border).map(|quad| quad.rounded(CARD_RADIUS));
    let inside = Quad::solid(x0 + 1.0, y0 + 1.0, x1 - 1.0, y1 - 1.0, fill);
    edge.into_iter()
        .chain(inside.map(|quad| quad.rounded(CARD_RADIUS - 1)))
        .collect()
}

/// The hover fill over the card at `rect`, as a button under the
/// pointer is filled: inside its border, under its text.
pub(super) fn light_card(rect: [f32; 4], colors: ChatColors) -> Option<Quad> {
    let [x0, y0, x1, y1] = rect;
    Quad::solid(x0 + 1.0, y0 + 1.0, x1 - 1.0, y1 - 1.0, colors.card)
        .map(|quad| quad.rounded(CARD_RADIUS - 1))
}

/// Tag `glyphs`, those `label` was written as, with the working line's
/// shimmer from the muted gray to the text's, a glyph to each of its
/// characters but the blanks, which have none.
fn shimmer(glyphs: &mut [Quad], label: &str, colors: ChatColors) {
    let len = u16::try_from(label.chars().count()).unwrap_or(u16::MAX);
    for (quad, index) in glyphs.iter_mut().zip(drawn_places(label)) {
        quad.motion = Motion::Shimmer {
            index,
            len,
            base: quad.color,
            hi: colors.text,
        };
    }
}

/// The places of `label`'s characters that are drawn, the blanks left
/// out.
fn drawn_places(label: &str) -> Vec<u16> {
    (label.chars().enumerate())
        .filter(|(_, ch)| !ch.is_whitespace())
        .map(|(index, _)| u16::try_from(index).unwrap_or(u16::MAX))
        .collect()
}
