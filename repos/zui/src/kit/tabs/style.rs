//! The tab strip's default rules: muted labels, the body colour under
//! the pointer, and the selection's ink over the indicator's selection
//! fill. The strip has no padding: the indicator is placed from its
//! edge.

use crate::style::token::*;
use crate::style::{Declarations as D, Selector as S, State, StyleSheet};

/// The tab strip's root class.
pub const CLASS: &str = "tabs";
/// Each tab's class.
pub const TAB: &str = "tab";
/// The indicator's class.
pub const INDICATOR: &str = "tab-indicator";

/// The `tabs`, `tab` and `tab-indicator` rules.
#[must_use]
pub fn rules() -> StyleSheet {
    StyleSheet::new()
        .rule(
            S::class(CLASS),
            D::new().text(COLOR_TEXT_MUTED).type_style(TYPE_LABEL),
        )
        .rule(
            S::class(TAB),
            D::new()
                .radius(RADIUS_BUTTON)
                .padding_x(SPACE_S)
                .height(SIZE_ROW)
                .transition(DURATION_FOLD, EASING_STANDARD),
        )
        .rule(S::class(TAB).on(State::Hover), D::new().text(COLOR_TEXT))
        .rule(
            S::class(TAB).on(State::Selected),
            D::new().text(COLOR_ON_SELECTION),
        )
        .rule(
            S::class(INDICATOR),
            D::new().fill(COLOR_SELECTION).radius(RADIUS_BUTTON),
        )
}
