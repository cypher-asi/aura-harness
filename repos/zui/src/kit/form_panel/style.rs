//! The form panel's default rules: no card of its own (the panel around
//! it is the frame); facts as a muted label and a value in its tone; the
//! fields, status and buttons look as the modal's do.

use crate::style::token::*;
use crate::style::{Declarations as D, Selector as S, StyleSheet};

/// The `form-panel` rules.
#[must_use]
pub fn rules() -> StyleSheet {
    StyleSheet::new()
        .rule(
            S::class("form-panel"),
            D::new()
                .text(COLOR_TEXT)
                .type_style(TYPE_BODY)
                .padding_x(SPACE_S)
                .gap(SPACE_XS),
        )
        .rule(S::class("form-panel-fact"), D::new().gap(SPACE_S))
        .rule(
            S::class("form-panel-fact-label"),
            D::new().text(COLOR_TEXT_MUTED),
        )
        .rule(S::class("form-panel-fact-value"), D::new().text(COLOR_TEXT))
        .rule(
            S::class("form-panel-fact-value").variant("muted"),
            D::new().text(COLOR_TEXT_MUTED),
        )
        .rule(
            S::class("form-panel-fact-value").variant("success"),
            D::new().text(COLOR_SUCCESS),
        )
        .rule(
            S::class("form-panel-fact-value").variant("error"),
            D::new().text(COLOR_ERROR),
        )
}
