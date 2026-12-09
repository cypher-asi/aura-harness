//! The collapsible's default rules: a muted header on no fill at rest,
//! the body colour on the hover fill under the pointer, and the body
//! colour while open.

use crate::style::token::*;
use crate::style::{Declarations as D, Selector as S, State, StyleSheet};

/// The collapsible's root class.
pub const CLASS: &str = "collapsible";
/// Its header's class: the fold icon and the title, where it is clicked.
pub const HEADER: &str = "collapsible-header";
/// Its body box's class: the slot its owner fills.
pub const BODY: &str = "collapsible-body";

/// The `collapsible` rules.
#[must_use]
pub fn rules() -> StyleSheet {
    StyleSheet::new()
        .rule(S::class(CLASS), D::new().text(COLOR_TEXT_MUTED))
        .rule(S::class(CLASS).on(State::Open), D::new().text(COLOR_TEXT))
        .rule(
            S::class(HEADER),
            D::new()
                .radius(RADIUS_BUTTON)
                .padding_x(SPACE_S)
                .gap(SPACE_S)
                .height(SIZE_ROW)
                .type_style(TYPE_LABEL)
                .transition(DURATION_FOLD, EASING_STANDARD),
        )
        .rule(
            S::class(HEADER).on(State::Hover),
            D::new().fill(COLOR_SURFACE_HOVER).text(COLOR_TEXT),
        )
        .rule(
            S::class(HEADER).on(State::Focused),
            D::new().text(COLOR_TEXT),
        )
        .rule(
            S::class(BODY),
            D::new().text(COLOR_TEXT).type_style(TYPE_BODY),
        )
}
