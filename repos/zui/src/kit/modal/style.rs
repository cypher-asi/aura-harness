//! The modal's default rules: a raised card with a heading title; labels
//! in the body colour, the accent while focused and muted while
//! disabled; values indented under them, the caret's cell on the accent
//! and a selection on the selection fill; muted details and placeholders,
//! errors in the error colour, and the buttons at the end after a gap.

use crate::style::token::*;
use crate::style::{Declarations as D, Selector as S, State, StyleSheet};

/// The modal's root class, its card.
pub const CLASS: &str = "modal";
/// Its title's class.
pub const TITLE: &str = "modal-title";
/// Its body's class: the rows, the status and the buttons.
pub const BODY: &str = "modal-body";
/// A field row's class.
pub const FIELD: &str = "modal-field";
/// A field's label row's class.
pub const LABEL: &str = "modal-label";
/// The class of the `›` marker before the focused field's label.
pub const MARKER: &str = "modal-marker";
/// A field's value row's class.
pub const VALUE: &str = "modal-value";
/// The class of the char at the caret, lit.
pub const CARET: &str = "modal-caret";
/// The class of a value's selection.
pub const SELECTION: &str = "modal-selection";
/// The class of what an empty text field shows.
pub const PLACEHOLDER: &str = "modal-placeholder";
/// The class of the muted line under a value.
pub const DETAIL: &str = "modal-detail";
/// The class of the problem a confirm found under a field.
pub const ERROR: &str = "modal-error";
/// The status line's class, over the buttons.
pub const STATUS: &str = "modal-status";
/// The class of the gap before the buttons.
pub const GAP: &str = "modal-gap";
/// The class of the row of buttons.
pub const BUTTONS: &str = "modal-buttons";

/// The variant of a text field ([`super::FieldKind::Text`]).
pub const TEXT: &str = "text";
/// The variant of a secret field, its text shown as dots.
pub const SECRET: &str = "secret";
/// The variant of a choice, cycled with Left and Right.
pub const CHOICE: &str = "choice";
/// The variant of an action row.
pub const ACTION: &str = "action";

/// The `modal` rules.
#[must_use]
pub fn rules() -> StyleSheet {
    let mut sheet = card_rules();
    sheet.extend(&field_rules());
    sheet.extend(&text_rules());
    sheet
        .rule(S::class(GAP), D::new().height(SPACE_S))
        .rule(S::class(BUTTONS), D::new().gap(SPACE_S))
}

/// The card, its title and its body.
fn card_rules() -> StyleSheet {
    StyleSheet::new()
        .rule(
            S::class(CLASS),
            D::new()
                .fill(COLOR_SURFACE)
                .text(COLOR_TEXT)
                .border(BORDER_WIDTH, COLOR_BORDER)
                .radius(RADIUS_CARD)
                .padding(SPACE_M)
                .gap(SPACE_S)
                .shadow(SHADOW_POPUP),
        )
        .rule(
            S::class(TITLE),
            D::new().text(COLOR_TEXT).type_style(TYPE_HEADING),
        )
        .rule(
            S::class(BODY),
            D::new()
                .text(COLOR_TEXT)
                .type_style(TYPE_BODY)
                .gap(SPACE_XS),
        )
}

/// A field's label and marker.
fn field_rules() -> StyleSheet {
    StyleSheet::new()
        .rule(S::class(LABEL), D::new().text(COLOR_TEXT))
        .rule(
            S::class(LABEL).on(State::Focused),
            D::new().text(COLOR_ACCENT),
        )
        .rule(
            S::class(LABEL).on(State::Disabled),
            D::new().text(COLOR_TEXT_MUTED),
        )
        .rule(S::class(MARKER), D::new().text(COLOR_ACCENT))
}

/// A field's value, caret, selection and the lines under it.
fn text_rules() -> StyleSheet {
    StyleSheet::new()
        .rule(
            S::class(VALUE),
            D::new()
                .text(COLOR_TEXT)
                .padding_x(SPACE_L)
                .height(SIZE_INPUT),
        )
        .rule(
            S::class(VALUE).on(State::Disabled),
            D::new().text(COLOR_TEXT_MUTED),
        )
        .rule(
            S::class(CARET),
            D::new().fill(COLOR_ACCENT).text(COLOR_ON_ACCENT),
        )
        .rule(
            S::class(SELECTION),
            D::new().fill(COLOR_SELECTION).text(COLOR_ON_SELECTION),
        )
        .rule(S::class(PLACEHOLDER), D::new().text(COLOR_TEXT_MUTED))
        .rule(
            S::class(DETAIL),
            D::new().text(COLOR_TEXT_MUTED).padding_x(SPACE_L),
        )
        .rule(
            S::class(ERROR),
            D::new().text(COLOR_ERROR).padding_x(SPACE_L),
        )
        .rule(S::class(STATUS), D::new().text(COLOR_TEXT_MUTED))
}
