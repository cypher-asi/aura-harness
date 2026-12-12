//! What the painter lays over the blocks on screen: the light of a block
//! a jump landed on, the text selected, the underline of the link under
//! the pointer, and the hover of the plan card or the image under it.

use super::{ChatCanvas, ChatPainter};
use crate::chat::attach::light_image;
use crate::chat::hits::SpotKind;
use crate::chat::hover::underline_link;
use crate::chat::plan_card::light_card;
use crate::chat::select::{ink_selected, ink_toward, lift_selected, light};
use crate::scene::Layers;
use crate::zui_paint;
use aura_ui_terminal::view::chat::{AttachmentItem, HostedChat};

/// Pixels the flash on a block a jump landed on reaches past its text.
const FLASH_MARGIN: f32 = 6.0;

impl ChatPainter {
    /// Flash the block a jump just landed on: the accent over its fills
    /// and under its text, its glyphs inked to read on it, both as strong
    /// as the flash is at `canvas.now` (`ChatFlash::strength`), so it
    /// fades back to the block's own look. It spans the text's column,
    /// past the avatar's gutter; images and color glyphs keep their own
    /// colors, as they are drawn over it in theirs.
    pub(super) fn flash(
        &self,
        (view, canvas): (&HostedChat, &ChatCanvas<'_>),
        placed: &[(u64, f32)],
        drawn: &mut Layers,
    ) {
        let Some(flash) = view.flash else {
            return;
        };
        let strength = flash.strength(canvas.now);
        if strength <= 0.0 {
            return;
        }
        let Some((kept, top)) = (placed.iter())
            .find(|(placed, _)| *placed == flash.block)
            .and_then(|(id, top)| Some((self.blocks.get(id)?, *top)))
        else {
            return;
        };
        let colors = canvas.colors;
        let [r, g, b, _] = colors.accent;
        #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
        let alpha = (255.0 * strength).round().clamp(0.0, 255.0) as u8;
        let (left, width) = kept.reach();
        let (x0, x1) = (left - FLASH_MARGIN, left + width + FLASH_MARGIN);
        let (y0, y1) = (top - FLASH_MARGIN, top + kept.painted.height + FLASH_MARGIN);
        let banded = drawn.under.len();
        let band = zui_paint::rgba_quad([x0, y0, x1, y1], [r, g, b, alpha], 0);
        drawn.under.extend(band.map(|quad| quad.rounded(6)));
        let band = drawn.under.get(banded..).unwrap_or_default();
        ink_toward(&mut drawn.over, band, (colors.selected_text, strength));
    }

    /// Underline the link under the pointer, when its block is on screen
    /// and no group of steps is folding (the blocks move under it then).
    pub(super) fn underline(
        &self,
        canvas: &ChatCanvas<'_>,
        (placed, font_size): (&[(u64, f32)], f32),
        drawn: &mut Layers,
    ) {
        let Some((id, link)) = canvas.hovered_link else {
            return;
        };
        if self.folds.active(canvas.now) {
            return;
        }
        let Some((kept, top)) = (placed.iter())
            .find(|(placed, _)| *placed == id)
            .and_then(|(id, top)| Some((self.blocks.get(id)?, top.round())))
        else {
            return;
        };
        let thickness = crate::theme::underline_thickness(font_size);
        underline_link(
            &kept.painted.spots,
            (top, link),
            thickness,
            &mut drawn.under,
        );
    }

    /// Light the plan card under the pointer with the hover fill, over
    /// its fill and under its text, when its block is on screen and no
    /// group of steps is folding.
    pub(super) fn light_plan(
        &self,
        canvas: &ChatCanvas<'_>,
        placed: &[(u64, f32)],
        drawn: &mut Layers,
    ) {
        let Some(id) = canvas.hovered_plan else {
            return;
        };
        if self.folds.active(canvas.now) {
            return;
        }
        let Some((kept, top)) = (placed.iter())
            .find(|(placed, _)| *placed == id)
            .and_then(|(id, top)| Some((self.blocks.get(id)?, top.round())))
        else {
            return;
        };
        let spots = kept.painted.spots.iter();
        for spot in spots.filter(|spot| matches!(spot.kind, SpotKind::Plan)) {
            let [x0, y0, x1, y1] = spot.rect;
            drawn
                .under
                .extend(light_card([x0, top + y0, x1, top + y1], canvas.colors));
        }
    }

    /// Light the image under the pointer, its border and a veil over its
    /// pixels, when its block is on screen and no group of steps is
    /// folding. A file's card is not lit.
    pub(super) fn light_hovered_image(
        &self,
        (view, canvas): (&HostedChat, &ChatCanvas<'_>),
        placed: &[(u64, f32)],
        drawn: &mut Layers,
    ) {
        let Some((id, index)) = canvas.hovered_image else {
            return;
        };
        let is_image = (view.doc.blocks.iter())
            .find(|block| block.id == id)
            .and_then(|block| block.attachments().iter().find(|item| item.index == index))
            .is_some_and(AttachmentItem::has_thumbnail);
        if !is_image || self.folds.active(canvas.now) {
            return;
        }
        let Some((kept, top)) = (placed.iter())
            .find(|(placed, _)| *placed == id)
            .and_then(|(id, top)| Some((self.blocks.get(id)?, top.round())))
        else {
            return;
        };
        let spot = (kept.painted.spots.iter())
            .find(|spot| matches!(spot.kind, SpotKind::Attachment { index: at } if at == index));
        if let Some(spot) = spot {
            let [x0, y0, x1, y1] = spot.rect;
            light_image([x0, top + y0, x1, top + y1], canvas.colors, drawn);
        }
    }

    /// Fill the selected text of the blocks on screen with the accent,
    /// under the text, and ink its glyphs to read on it.
    pub(super) fn light(
        &self,
        (view, canvas): (&HostedChat, &ChatCanvas<'_>),
        placed: &[(u64, f32)],
        drawn: &mut Layers,
    ) {
        let Some((first, last)) = canvas.selection.filter(|(first, last)| first != last) else {
            return;
        };
        let blocks = &view.doc.blocks;
        let place = |id: u64| blocks.iter().position(|block| block.id == id);
        let (Some(from), Some(to)) = (place(first.block), place(last.block)) else {
            return;
        };
        let color = canvas.colors.accent;
        let shaded = drawn.under.len();
        let mut at = 0;
        for (id, top) in placed {
            // The blocks on screen come in the doc's order.
            let Some(index) = (blocks.iter().skip(at).position(|block| block.id == *id))
                .map(|index| index + at)
                .or_else(|| place(*id))
            else {
                continue;
            };
            at = index;
            if let Some(kept) = self.blocks.get(id) {
                let order = (index.cmp(&from), index.cmp(&to));
                let spots = &kept.painted.spots;
                light(
                    spots,
                    (*id, top.round()),
                    (first, last),
                    order,
                    (color, &mut drawn.under),
                );
            }
        }
        let (before, shades) = drawn.under.split_at(shaded.min(drawn.under.len()));
        let ink = canvas.colors.selected_text;
        ink_selected(&mut drawn.over, shades, ink);
        // Icons and shapes are drawn with the fills, under the shades:
        // their inked copies go over them, with the glyphs.
        let lifted = lift_selected(before, shades, ink);
        drawn.over.extend(lifted);
    }
}
