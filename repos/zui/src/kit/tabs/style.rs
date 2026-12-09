//! The tab strip's default rules: muted labels, the body colour under
//! the pointer, and the selection's ink over the indicator's selection
//! fill. The strip has no padding: the indicator is placed from its
//! edge.

use crate::style::token::*;
use crate::style::{Declarations as D, Selector as S, State, StyleSheet};

/// The `tabs`, `tab` and `tab-indicator` rules.
#[must_use]
pub fn rules() -> StyleSheet {
    StyleSheet::new()
        .rule(
            S::class("tabs"),
            D::new().text(COLOR_TEXT_MUTED).type_style(TYPE_LABEL),
        )
        .rule(
            S::class("tab"),
            D::new()
                .radius(RADIUS_BUTTON)
                .padding_x(SPACE_S)
                .height(SIZE_ROW)
                .transition(DURATION_FOLD, EASING_STANDARD),
        )
        .rule(S::class("tab").on(State::Hover), D::new().text(COLOR_TEXT))
        .rule(
            S::class("tab").on(State::Selected),
            D::new().text(COLOR_ON_SELECTION),
        )
        .rule(
            S::class("tab-indicator"),
            D::new().fill(COLOR_SELECTION).radius(RADIUS_BUTTON),
        )
}
