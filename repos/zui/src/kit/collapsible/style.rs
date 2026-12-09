//! The collapsible's default rules: a muted header on no fill at rest,
//! the body colour on the hover fill under the pointer, and the body
//! colour while open.

use crate::style::token::*;
use crate::style::{Declarations as D, Selector as S, State, StyleSheet};

/// The `collapsible` rules.
#[must_use]
pub fn rules() -> StyleSheet {
    StyleSheet::new()
        .rule(S::class("collapsible"), D::new().text(COLOR_TEXT_MUTED))
        .rule(
            S::class("collapsible").on(State::Open),
            D::new().text(COLOR_TEXT),
        )
        .rule(
            S::class("collapsible-header"),
            D::new()
                .radius(RADIUS_BUTTON)
                .padding_x(SPACE_S)
                .gap(SPACE_S)
                .height(SIZE_ROW)
                .type_style(TYPE_LABEL)
                .transition(DURATION_FOLD, EASING_STANDARD),
        )
        .rule(
            S::class("collapsible-header").on(State::Hover),
            D::new().fill(COLOR_SURFACE_HOVER).text(COLOR_TEXT),
        )
        .rule(
            S::class("collapsible-header").on(State::Focused),
            D::new().text(COLOR_TEXT),
        )
        .rule(
            S::class("collapsible-body"),
            D::new().text(COLOR_TEXT).type_style(TYPE_BODY),
        )
}
