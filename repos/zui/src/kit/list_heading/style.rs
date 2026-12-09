//! The list heading's default rules: a muted row, the body colour under
//! the pointer or focused; the label in the heading type style, which
//! sets it in capitals; the count at its right in secondary terminal
//! text, the code type style in the muted colour; a faint chevron.

use crate::style::token::*;
use crate::style::{Declarations as D, Selector as S, State, StyleSheet};

/// The `list-heading` rules.
#[must_use]
pub fn rules() -> StyleSheet {
    StyleSheet::new()
        .rule(
            S::class("list-heading"),
            D::new()
                .text(COLOR_TEXT_MUTED)
                .padding_x(SPACE_S)
                .gap(SPACE_S)
                .height(SIZE_ROW)
                .type_style(TYPE_LABEL)
                .transition(DURATION_FOLD, EASING_STANDARD),
        )
        .rule(
            S::class("list-heading").on(State::Hover),
            D::new().text(COLOR_TEXT),
        )
        .rule(
            S::class("list-heading").on(State::Focused),
            D::new().text(COLOR_TEXT),
        )
        .rule(
            S::class("list-heading-label"),
            D::new().type_style(TYPE_HEADING),
        )
        .rule(
            S::class("list-heading-count"),
            D::new().text(COLOR_TEXT_MUTED).type_style(TYPE_CODE),
        )
        .rule(
            S::class("list-heading-chevron"),
            D::new().text(COLOR_TEXT_FAINT).width(SIZE_ICON),
        )
}
