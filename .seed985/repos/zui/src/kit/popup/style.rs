//! The popup's default rules: a raised card with a border, the card's
//! corners and the popup shadow, in body text.

use crate::style::token::*;
use crate::style::{Declarations as D, Selector as S, StyleSheet};

/// The popup's root class, on the layer it is laid out in.
pub const CLASS: &str = "popup";
/// Its card's class: the box its content is moved into.
pub const CARD: &str = "popup-card";

/// The `popup` rules.
#[must_use]
pub fn rules() -> StyleSheet {
    StyleSheet::new().rule(
        S::class(CARD),
        D::new()
            .fill(COLOR_SURFACE)
            .text(COLOR_TEXT)
            .border(BORDER_WIDTH, COLOR_BORDER)
            .radius(RADIUS_CARD)
            .padding(SPACE_S)
            .shadow(SHADOW_POPUP)
            .type_style(TYPE_BODY),
    )
}
