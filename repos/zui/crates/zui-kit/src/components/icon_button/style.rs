//! The icon button's default rules: the icon button's square.

use zui::style::token::*;
use zui::style::{Declarations as D, Selector as S, StyleSheet};

/// The `icon-button` rules.
#[must_use]
pub fn rules() -> StyleSheet {
    StyleSheet::new().rule(
        S::class("icon-button"),
        D::new()
            .width(SIZE_ICON_BUTTON)
            .height(SIZE_ICON_BUTTON)
            .padding(SPACE_XS)
            .radius(RADIUS_BUTTON),
    )
}
