//! The divider's default rules: a border-wide rule in the border
//! colour, the accent while dragged.

use crate::style::token::*;
use crate::style::{Declarations as D, Selector as S, State, StyleSheet};

/// The `divider` rules.
#[must_use]
pub fn rules() -> StyleSheet {
    StyleSheet::new()
        .rule(S::class("divider"), D::new().fill(COLOR_BORDER))
        .rule(
            S::class("divider").variant("vertical"),
            D::new().width(BORDER_WIDTH),
        )
        .rule(
            S::class("divider").variant("horizontal"),
            D::new().height(BORDER_WIDTH),
        )
        .rule(
            S::class("divider").on(State::Pressed),
            D::new().fill(COLOR_ACCENT),
        )
}
