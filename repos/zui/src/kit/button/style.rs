//! The button's default rules: muted words on no fill at rest, the body
//! colour on the hover fill under the pointer, the accent once done or
//! selected, faint when disabled.

use crate::style::token::*;
use crate::style::{Declarations as D, Selector as S, State, StyleSheet};

/// The button's root class.
pub const CLASS: &str = "button";
/// Its icon's class.
pub const ICON: &str = "button-icon";
/// Its label's class.
pub const LABEL: &str = "button-label";

/// The variant of a button in a row or heading ([`super::ButtonSize::Small`]).
pub const SMALL: &str = "small";
/// The variant of a button in a bar, dialog or page header.
pub const LARGE: &str = "large";
/// The variant of a button showing an icon alone.
pub const ICON_ONLY: &str = "icon";
/// The variant of a dialog's buttons ([`crate::kit::Modal`]).
pub const DIALOG: &str = "dialog";
/// The variant of a dialog's primary button, its confirm.
pub const PRIMARY: &str = "primary";

/// The `button` rules.
#[must_use]
pub fn rules() -> StyleSheet {
    let mut sheet = state_rules();
    sheet.extend(&dialog_rules());
    sheet
}

/// The button at rest and in each state.
fn state_rules() -> StyleSheet {
    StyleSheet::new()
        .rule(
            S::class(CLASS),
            D::new()
                .text(COLOR_TEXT_MUTED)
                .radius(RADIUS_BUTTON)
                .padding_x(SPACE_S)
                .gap(SPACE_S)
                .height(SIZE_ROW)
                .type_style(TYPE_LABEL)
                .transition(DURATION_FOLD, EASING_STANDARD),
        )
        .rule(S::class(CLASS).variant(LARGE), D::new().padding_x(SPACE_M))
        .rule(
            S::class(CLASS).variant(ICON_ONLY),
            D::new().padding_x(SPACE_XS).width(SIZE_ICON_BUTTON),
        )
        .rule(
            S::class(CLASS).on(State::Hover),
            D::new().fill(COLOR_SURFACE_HOVER).text(COLOR_TEXT),
        )
        .rule(
            S::class(CLASS).on(State::Focused),
            D::new().text(COLOR_TEXT),
        )
        .rule(
            S::class(CLASS).on(State::Selected),
            D::new().text(COLOR_ACCENT),
        )
        .rule(
            S::class(CLASS).on(State::Done),
            D::new().text(COLOR_SUCCESS),
        )
        .rule(
            S::class(CLASS).on(State::Disabled),
            D::new().text(COLOR_TEXT_FAINT),
        )
}

/// A dialog's buttons ([`crate::kit::Modal`]): the focused one on the selection
/// fill, the primary one in the accent, filled with it while focused.
fn dialog_rules() -> StyleSheet {
    StyleSheet::new()
        .rule(
            S::class(CLASS).variant(PRIMARY),
            D::new().text(COLOR_ACCENT),
        )
        .rule(
            S::class(CLASS).variant(DIALOG).on(State::Focused),
            D::new().fill(COLOR_SELECTION).text(COLOR_ON_SELECTION),
        )
        .rule(
            S::class(CLASS).variant(PRIMARY).on(State::Focused),
            D::new().fill(COLOR_ACCENT).text(COLOR_ON_ACCENT),
        )
}
