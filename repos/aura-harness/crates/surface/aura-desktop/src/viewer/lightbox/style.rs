//! The lightbox's look: black at [`BACKDROP_ALPHA`] over the app, the
//! caption in the proportional face at the font's size, a grid row
//! tall, muted, and the image icon muted, or faint for an image that
//! can't be read.

use super::BACKDROP_ALPHA;
use crate::grid::{Metrics, Palette};
use zui::style::token::{COLOR_TEXT_FAINT, COLOR_TEXT_MUTED};
use zui::style::{
    Declarations, Family, Selector, StyleSheet, TextAlign, TextStyle, Token, TokenValue, Tokens,
};
use zui::Color;

/// The backdrop's colour.
pub const SCRIM: Token = Token::new("aura.color.scrim");
/// The caption's type.
pub const CAPTION: Token = Token::new("aura.type.caption");

/// The lightbox's tokens at `metrics`.
#[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
pub fn tokens(_: &Palette, metrics: &Metrics) -> Tokens {
    let alpha = (BACKDROP_ALPHA * 255.0).round() as u8;
    let size = metrics.font_size;
    Tokens::new()
        .with(SCRIM, TokenValue::Color(Color::rgba(0, 0, 0, alpha)))
        .with(
            CAPTION,
            TokenValue::Type(TextStyle {
                size,
                line: metrics.cell.height / size,
                family: Family::Sans,
                ..TextStyle::default()
            }),
        )
}

/// The lightbox's rules.
pub fn rules() -> StyleSheet {
    StyleSheet::new()
        .rule(
            Selector::class("lightbox"),
            Declarations::new()
                .type_style(CAPTION)
                .text(COLOR_TEXT_MUTED),
        )
        .rule(
            Selector::class("lightbox-backdrop"),
            Declarations::new().fill(SCRIM),
        )
        .rule(
            Selector::class("lightbox-icon").variant("failed"),
            Declarations::new().text(COLOR_TEXT_FAINT),
        )
        .rule(
            Selector::class("lightbox-caption"),
            Declarations::new().text_align(TextAlign::Center),
        )
}
