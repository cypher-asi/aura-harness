//! The menu's default rules: a card of items in the body colour, at
//! least `size.menu-min-width` wide while the screen has the room, the
//! highlighted one on the selection fill, disabled ones faint, and
//! shortcuts muted.

use crate::style::token::*;
use crate::style::{Declarations as D, Selector as S, State, StyleSheet};

/// The menu's root class.
pub const CLASS: &str = "menu";
/// Each item's class.
pub const ITEM: &str = "menu-item";
/// An item's shortcut's class.
pub const SHORTCUT: &str = "menu-shortcut";

/// The `menu`, `menu-item` and `menu-shortcut` rules.
#[must_use]
pub fn rules() -> StyleSheet {
    StyleSheet::new()
        .rule(
            S::class(CLASS),
            D::new()
                .fill(COLOR_SURFACE)
                .text(COLOR_TEXT)
                .border(BORDER_WIDTH, COLOR_BORDER)
                .radius(RADIUS_CARD)
                .padding(SPACE_XS)
                .min_width(SIZE_MENU_MIN_WIDTH)
                .shadow(SHADOW_POPUP)
                .type_style(TYPE_LABEL),
        )
        .rule(
            S::class(ITEM),
            D::new()
                .radius(RADIUS_BUTTON)
                .padding_x(SPACE_S)
                .gap(SPACE_M)
                .height(SIZE_ROW)
                .transition(DURATION_FOLD, EASING_STANDARD),
        )
        .rule(
            S::class(ITEM).on(State::Selected),
            D::new().fill(COLOR_SELECTION).text(COLOR_ON_SELECTION),
        )
        .rule(
            S::class(ITEM).on(State::Disabled),
            D::new().text(COLOR_TEXT_FAINT),
        )
        .rule(S::class(SHORTCUT), D::new().text(COLOR_TEXT_MUTED))
}
