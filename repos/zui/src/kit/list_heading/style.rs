//! The list heading's default rules: a muted row, the body colour under
//! the pointer or focused; the label in the heading type style, which
//! sets it in capitals; the count at its right in secondary terminal
//! text, the code type style in the muted colour; a faint chevron.

use crate::style::token::*;
use crate::style::{Declarations as D, Selector as S, State, StyleSheet};

/// The list heading's root class.
pub const CLASS: &str = "list-heading";
/// Its label's class.
pub const LABEL: &str = "list-heading-label";
/// Its count's class.
pub const COUNT: &str = "list-heading-count";
/// Its fold chevron's class.
pub const CHEVRON: &str = "list-heading-chevron";

/// The `list-heading` rules.
#[must_use]
pub fn rules() -> StyleSheet {
    StyleSheet::new()
        .rule(
            S::class(CLASS),
            D::new()
                .text(COLOR_TEXT_MUTED)
                .padding_x(SPACE_S)
                .gap(SPACE_S)
                .height(SIZE_ROW)
                .type_style(TYPE_LABEL)
                .transition(DURATION_FOLD, EASING_STANDARD),
        )
        .rule(S::class(CLASS).on(State::Hover), D::new().text(COLOR_TEXT))
        .rule(
            S::class(CLASS).on(State::Focused),
            D::new().text(COLOR_TEXT),
        )
        .rule(S::class(LABEL), D::new().type_style(TYPE_HEADING))
        .rule(
            S::class(COUNT),
            D::new().text(COLOR_TEXT_MUTED).type_style(TYPE_CODE),
        )
        .rule(
            S::class(CHEVRON),
            D::new().text(COLOR_TEXT_FAINT).width(SIZE_ICON),
        )
}
