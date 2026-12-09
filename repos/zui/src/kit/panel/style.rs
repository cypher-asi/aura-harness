//! The panel's default rules: a card on the surface, a muted header
//! with the title in the heading style, and the body in the body style.

use crate::style::token::*;
use crate::style::{Declarations as D, Selector as S, StyleSheet};

/// The panel's root class.
pub const CLASS: &str = "panel";
/// Its header's class: the title, then the actions.
pub const HEADER: &str = "panel-header";
/// Its title's class.
pub const TITLE: &str = "panel-title";
/// Its body box's class: the slot its owner fills.
pub const BODY: &str = "panel-body";

/// The `panel`, `panel-header`, `panel-title` and `panel-body` rules.
#[must_use]
pub fn rules() -> StyleSheet {
    StyleSheet::new()
        .rule(
            S::class(CLASS),
            D::new()
                .fill(COLOR_SURFACE)
                .text(COLOR_TEXT)
                .border(BORDER_WIDTH, COLOR_BORDER)
                .radius(RADIUS_CARD),
        )
        .rule(
            S::class(HEADER),
            D::new()
                .text(COLOR_TEXT_MUTED)
                .padding_x(SPACE_S)
                .gap(SPACE_S),
        )
        .rule(
            S::class(TITLE),
            D::new().text(COLOR_TEXT).type_style(TYPE_HEADING),
        )
        .rule(
            S::class(BODY),
            D::new().padding(SPACE_S).type_style(TYPE_BODY),
        )
}
