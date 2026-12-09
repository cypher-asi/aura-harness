//! The tooltip's default rules: a tight card in label type.

use crate::kit::popup;
use crate::style::token::*;
use crate::style::{Declarations as D, Selector as S, StyleSheet};

/// The tooltip's root class, added to the popup's.
pub const CLASS: &str = "tooltip";
/// The variant of its popup's card ([`popup::CARD`]).
pub const CARD_VARIANT: &str = "tooltip";

/// The `tooltip` rules.
#[must_use]
pub fn rules() -> StyleSheet {
    StyleSheet::new().rule(
        S::class(popup::CARD).variant(CARD_VARIANT),
        D::new()
            .padding_x(SPACE_S)
            .padding_y(SPACE_XS)
            .type_style(TYPE_LABEL),
    )
}
