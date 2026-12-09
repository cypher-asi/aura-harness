//! The tooltip's default rules: a tight card in label type.

use crate::style::token::*;
use crate::style::{Declarations as D, Selector as S, StyleSheet};

/// The `tooltip` rules.
#[must_use]
pub fn rules() -> StyleSheet {
    StyleSheet::new().rule(
        S::class("popup-card").variant("tooltip"),
        D::new()
            .padding_x(SPACE_S)
            .padding_y(SPACE_XS)
            .type_style(TYPE_LABEL),
    )
}
