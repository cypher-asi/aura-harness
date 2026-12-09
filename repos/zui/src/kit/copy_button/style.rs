//! The copy button's default rules: the success colour while done.

use crate::style::token::*;
use crate::style::{Declarations as D, Selector as S, State, StyleSheet};

/// The `copy-button` rules.
#[must_use]
pub fn rules() -> StyleSheet {
    StyleSheet::new().rule(
        S::class("copy-button").on(State::Done),
        D::new().text(COLOR_SUCCESS),
    )
}
