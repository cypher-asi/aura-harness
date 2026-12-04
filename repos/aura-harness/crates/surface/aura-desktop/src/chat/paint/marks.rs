//! What the painter lays over the blocks on screen besides the
//! selection: the light of a block a jump landed on, the underline of the
//! link under the pointer, and the hover fill of the plan card under it.

use super::{ChatCanvas, ChatColors, ChatPainter};
use crate::chat::hits::SpotKind;
use crate::chat::hover::underline_link;
use crate::chat::plan_card::light_card;
use crate::scene::{Layers, Quad};
use aura_ui_terminal::view::chat::HostedChat;

/// Pixels the light of a block a jump landed on reaches past it, and how
/// opaque it is.
const FLASH_MARGIN: f32 = 6.0;
const FLASH_ALPHA: u8 = 48;

impl ChatPainter {
    /// Light the block a jump just landed on, under its text.
    pub(super) fn flash(
        &self,
        (view, colors): (&HostedChat, ChatColors),
        placed: &[(u64, f32)],
        drawn: &mut Layers,
    ) {
        let Some(id) = view.flash else {
            return;
        };
        let Some((kept, top)) = (placed.iter())
            .find(|(placed, _)| *placed == id)
            .and_then(|(id, top)| Some((self.blocks.get(id)?, *top)))
        else {
            return;
        };
        let [r, g, b, _] = colors.accent;
        let (left, width) = (f32::from_bits(kept.frame.0), f32::from_bits(kept.frame.1));
        let (x0, x1) = (left - FLASH_MARGIN, left + width + FLASH_MARGIN);
        let (y0, y1) = (top - FLASH_MARGIN, top + kept.painted.height + FLASH_MARGIN);
        let band = Quad::solid(x0, y0, x1, y1, [r, g, b, FLASH_ALPHA]);
        drawn.under.extend(band.map(|quad| quad.rounded(6)));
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
}
