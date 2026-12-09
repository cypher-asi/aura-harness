//! The list's default rules: body text; the rows bring their own look.
//! The rows' column has no gap, so the content is the rows' heights.

use crate::style::token::*;
use crate::style::{Declarations as D, Selector as S, StyleSheet};

/// The `list` rules.
#[must_use]
pub fn rules() -> StyleSheet {
    StyleSheet::new().rule(
        S::class("list"),
        D::new().text(COLOR_TEXT).type_style(TYPE_BODY),
    )
}
