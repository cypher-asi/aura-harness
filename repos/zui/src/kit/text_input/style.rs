//! The text input's default rules: body text on the raised surface,
//! the hover fill under the pointer, faint words for the placeholder or
//! while disabled, the selection's colours, and an accent caret a
//! border wide.

use crate::style::token::*;
use crate::style::{Declarations as D, Selector as S, State, StyleSheet};

/// The `text-input` rules.
#[must_use]
pub fn rules() -> StyleSheet {
    StyleSheet::new()
        .rule(
            S::class("text-input"),
            D::new()
                .fill(COLOR_SURFACE)
                .text(COLOR_TEXT)
                .radius(RADIUS_BUTTON)
                .padding_x(SPACE_S)
                .height(SIZE_INPUT)
                .type_style(TYPE_BODY)
                .transition(DURATION_FOLD, EASING_STANDARD),
        )
        .rule(
            S::class("text-input").variant("placeholder"),
            D::new().text(COLOR_TEXT_FAINT),
        )
        .rule(
            S::class("text-input").on(State::Hover),
            D::new().fill(COLOR_SURFACE_HOVER),
        )
        .rule(
            S::class("text-input").on(State::Disabled),
            D::new().text(COLOR_TEXT_FAINT),
        )
        .rule(
            S::class("text-selection"),
            D::new().fill(COLOR_SELECTION).text(COLOR_ON_SELECTION),
        )
        .rule(
            S::class("caret"),
            D::new().fill(COLOR_ACCENT).width(BORDER_WIDTH),
        )
}
