//! The divider's default rules: a border-wide rule in the border
//! colour, the accent while dragged.

use crate::style::token::*;
use crate::style::{Declarations as D, Selector as S, State, StyleSheet};

/// The divider's root class.
pub const CLASS: &str = "divider";

/// The variant of a divider whose line runs top to bottom
/// ([`super::DividerOrientation::Vertical`]).
pub const VERTICAL: &str = "vertical";
/// The variant of a divider whose line runs left to right
/// ([`super::DividerOrientation::Horizontal`]).
pub const HORIZONTAL: &str = "horizontal";

/// The `divider` rules.
#[must_use]
pub fn rules() -> StyleSheet {
    StyleSheet::new()
        .rule(S::class(CLASS), D::new().fill(COLOR_BORDER))
        .rule(
            S::class(CLASS).variant(VERTICAL),
            D::new().width(BORDER_WIDTH),
        )
        .rule(
            S::class(CLASS).variant(HORIZONTAL),
            D::new().height(BORDER_WIDTH),
        )
        .rule(
            S::class(CLASS).on(State::Pressed),
            D::new().fill(COLOR_ACCENT),
        )
}
