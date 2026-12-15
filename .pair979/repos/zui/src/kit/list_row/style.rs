//! The list row's default rules: body text on no fill at rest, the
//! hover fill under the pointer, the selection's fill and ink once
//! selected, faint when disabled; a muted icon and detail and a faint
//! meta.

use crate::style::token::*;
use crate::style::{Declarations as D, Selector as S, State, StyleSheet};

/// The list row's root class.
pub const CLASS: &str = "list-row";
/// Its icon's class.
pub const ICON: &str = "list-row-icon";
/// Its name's class.
pub const NAME: &str = "list-row-name";
/// Its detail's class.
pub const DETAIL: &str = "list-row-detail";
/// Its meta's class.
pub const META: &str = "list-row-meta";

/// The `list-row` rules.
#[must_use]
pub fn rules() -> StyleSheet {
    StyleSheet::new()
        .rule(
            S::class(CLASS),
            D::new()
                .text(COLOR_TEXT)
                .radius(RADIUS_BUTTON)
                .padding_x(SPACE_S)
                .gap(SPACE_S)
                .height(SIZE_ROW)
                .type_style(TYPE_BODY)
                .transition(DURATION_FOLD, EASING_STANDARD),
        )
        .rule(
            S::class(CLASS).on(State::Hover),
            D::new().fill(COLOR_SURFACE_HOVER),
        )
        .rule(
            S::class(CLASS).on(State::Selected),
            D::new().fill(COLOR_SELECTION).text(COLOR_ON_SELECTION),
        )
        .rule(
            S::class(CLASS).on(State::Disabled),
            D::new().text(COLOR_TEXT_FAINT),
        )
        .rule(
            S::class(ICON),
            D::new().text(COLOR_TEXT_MUTED).width(SIZE_ICON),
        )
        .rule(S::class(DETAIL), D::new().text(COLOR_TEXT_MUTED))
        .rule(
            S::class(META),
            D::new().text(COLOR_TEXT_FAINT).type_style(TYPE_LABEL),
        )
}
