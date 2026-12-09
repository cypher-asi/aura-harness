//! The copy button's default rules: the success colour while done.

use crate::style::token::*;
use crate::style::{Declarations as D, Selector as S, State, StyleSheet};

/// The copy button's root class, added to the button's.
pub const CLASS: &str = "copy-button";

/// The `copy-button` rules.
#[must_use]
pub fn rules() -> StyleSheet {
    StyleSheet::new().rule(
        S::class(CLASS).on(State::Done),
        D::new().text(COLOR_SUCCESS),
    )
}
