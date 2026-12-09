//! The form panel's default rules: no card of its own (the panel around
//! it is the frame); facts as a muted label and a value in its tone; the
//! fields, status and buttons look as the modal's do.

use crate::style::token::*;
use crate::style::{Declarations as D, Selector as S, StyleSheet};

/// The form panel's root class.
pub const CLASS: &str = "form-panel";
/// A fact row's class.
pub const FACT: &str = "form-panel-fact";
/// A fact's label's class.
pub const FACT_LABEL: &str = "form-panel-fact-label";
/// A fact's value's class.
pub const FACT_VALUE: &str = "form-panel-fact-value";

/// The variant of a value in the body colour ([`super::FactTone::Plain`]).
pub const PLAIN: &str = "plain";
/// The variant of a muted value, one that matters less.
pub const MUTED: &str = "muted";
/// The variant of a value in the success colour: connected, on.
pub const SUCCESS: &str = "success";
/// The variant of a value in the error colour: failed.
pub const ERROR: &str = "error";

/// The `form-panel` rules.
#[must_use]
pub fn rules() -> StyleSheet {
    StyleSheet::new()
        .rule(
            S::class(CLASS),
            D::new()
                .text(COLOR_TEXT)
                .type_style(TYPE_BODY)
                .padding_x(SPACE_S)
                .gap(SPACE_XS),
        )
        .rule(S::class(FACT), D::new().gap(SPACE_S))
        .rule(S::class(FACT_LABEL), D::new().text(COLOR_TEXT_MUTED))
        .rule(S::class(FACT_VALUE), D::new().text(COLOR_TEXT))
        .rule(
            S::class(FACT_VALUE).variant(MUTED),
            D::new().text(COLOR_TEXT_MUTED),
        )
        .rule(
            S::class(FACT_VALUE).variant(SUCCESS),
            D::new().text(COLOR_SUCCESS),
        )
        .rule(
            S::class(FACT_VALUE).variant(ERROR),
            D::new().text(COLOR_ERROR),
        )
}
