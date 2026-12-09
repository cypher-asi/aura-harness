//! The panel's default rules: a card on the surface, a muted header
//! with the title in the heading style, and the body in the body style.

use crate::style::token::*;
use crate::style::{Declarations as D, Selector as S, StyleSheet};

/// The `panel`, `panel-header`, `panel-title` and `panel-body` rules.
#[must_use]
pub fn rules() -> StyleSheet {
    StyleSheet::new()
        .rule(
            S::class("panel"),
            D::new()
                .fill(COLOR_SURFACE)
                .text(COLOR_TEXT)
                .border(BORDER_WIDTH, COLOR_BORDER)
                .radius(RADIUS_CARD),
        )
        .rule(
            S::class("panel-header"),
            D::new()
                .text(COLOR_TEXT_MUTED)
                .padding_x(SPACE_S)
                .gap(SPACE_S),
        )
        .rule(
            S::class("panel-title"),
            D::new().text(COLOR_TEXT).type_style(TYPE_HEADING),
        )
        .rule(
            S::class("panel-body"),
            D::new().padding(SPACE_S).type_style(TYPE_BODY),
        )
}
