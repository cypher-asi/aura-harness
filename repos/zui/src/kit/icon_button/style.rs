//! The icon button's default rules: the icon button's square.

use crate::style::token::*;
use crate::style::{Declarations as D, Selector as S, StyleSheet};

/// The icon button's root class, added to the button's.
pub const CLASS: &str = "icon-button";

/// The `icon-button` rules.
#[must_use]
pub fn rules() -> StyleSheet {
    StyleSheet::new().rule(
        S::class(CLASS),
        D::new()
            .width(SIZE_ICON_BUTTON)
            .height(SIZE_ICON_BUTTON)
            .padding(SPACE_XS)
            .radius(RADIUS_BUTTON),
    )
}
