//! The modal's default rules: a raised card with a heading title; labels
//! in the body colour, the accent while focused and muted while
//! disabled; values indented under them, the caret's cell on the accent
//! and a selection on the selection fill; muted details and placeholders,
//! errors in the error colour, and the buttons at the end after a gap.

use crate::style::token::*;
use crate::style::{Declarations as D, Selector as S, State, StyleSheet};

/// The `modal` rules.
#[must_use]
pub fn rules() -> StyleSheet {
    let mut sheet = card_rules();
    sheet.extend(&field_rules());
    sheet.extend(&text_rules());
    sheet
        .rule(S::class("modal-gap"), D::new().height(SPACE_S))
        .rule(S::class("modal-buttons"), D::new().gap(SPACE_S))
}

/// The card, its title and its body.
fn card_rules() -> StyleSheet {
    StyleSheet::new()
        .rule(
            S::class("modal"),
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
            S::class("modal-title"),
            D::new().text(COLOR_TEXT).type_style(TYPE_HEADING),
        )
        .rule(
            S::class("modal-body"),
            D::new()
                .text(COLOR_TEXT)
                .type_style(TYPE_BODY)
                .gap(SPACE_XS),
        )
}

/// A field's label and marker.
fn field_rules() -> StyleSheet {
    StyleSheet::new()
        .rule(S::class("modal-label"), D::new().text(COLOR_TEXT))
        .rule(
            S::class("modal-label").on(State::Focused),
            D::new().text(COLOR_ACCENT),
        )
        .rule(
            S::class("modal-label").on(State::Disabled),
            D::new().text(COLOR_TEXT_MUTED),
        )
        .rule(S::class("modal-marker"), D::new().text(COLOR_ACCENT))
}

/// A field's value, caret, selection and the lines under it.
fn text_rules() -> StyleSheet {
    StyleSheet::new()
        .rule(
            S::class("modal-value"),
            D::new()
                .text(COLOR_TEXT)
                .padding_x(SPACE_L)
                .height(SIZE_INPUT),
        )
        .rule(
            S::class("modal-value").on(State::Disabled),
            D::new().text(COLOR_TEXT_MUTED),
        )
        .rule(
            S::class("modal-caret"),
            D::new().fill(COLOR_ACCENT).text(COLOR_ON_ACCENT),
        )
        .rule(
            S::class("modal-selection"),
            D::new().fill(COLOR_SELECTION).text(COLOR_ON_SELECTION),
        )
        .rule(
            S::class("modal-placeholder"),
            D::new().text(COLOR_TEXT_MUTED),
        )
        .rule(
            S::class("modal-detail"),
            D::new().text(COLOR_TEXT_MUTED).padding_x(SPACE_L),
        )
        .rule(
            S::class("modal-error"),
            D::new().text(COLOR_ERROR).padding_x(SPACE_L),
        )
        .rule(S::class("modal-status"), D::new().text(COLOR_TEXT_MUTED))
}
