//! The overview's look: the row's cards on the page's colour, the `+`
//! card lit as an icon box is under the pointer, the desktops' numbers
//! in the label type (the front one's in the page's ink, the others
//! muted), a placeholder's number twice as large, and a faint ring round
//! the desktop under the pointer. The desktop in front has no ring: it
//! stands out by being drawn larger ([`super::layout::FRONT_SCALE`]).

use crate::grid::{Metrics, Palette};
use crate::tab_bar::label_size;
use crate::tab_bar::style::FG;
use crate::text::LABEL_LINE_EM;
use zui::style::token::{
    BORDER_WIDTH, COLOR_BACKGROUND, COLOR_SURFACE_HOVER, COLOR_TEXT_MUTED, RADIUS_CARD, TYPE_LABEL,
};
use zui::style::{
    Declarations, Selector, StyleSheet, TextAlign, TextStyle, Token, TokenValue, Tokens,
};
use zui::State;

/// A placeholder's number.
pub const BIG_NUMBER: Token = Token::new("aura.type.overview-number");

/// The overview's tokens at `metrics`.
pub fn tokens(_: &Palette, metrics: &Metrics) -> Tokens {
    let big = TextStyle {
        size: (label_size(metrics) * 2.0).round(),
        line: LABEL_LINE_EM,
        ..TextStyle::default()
    };
    Tokens::new().with(BIG_NUMBER, TokenValue::Type(big))
}

/// The overview's rules.
pub fn rules() -> StyleSheet {
    let centred = || Declarations::new().text_align(TextAlign::Center);
    StyleSheet::new()
        .rule(
            Selector::class("overview-row"),
            Declarations::new()
                .type_style(TYPE_LABEL)
                .text(COLOR_TEXT_MUTED),
        )
        .rule(
            Selector::class("overview-placeholder"),
            Declarations::new()
                .fill(COLOR_BACKGROUND)
                .radius(RADIUS_CARD),
        )
        .rule(
            Selector::class("overview-big-number"),
            centred().type_style(BIG_NUMBER),
        )
        .rule(Selector::class("overview-number"), centred())
        .rule(
            Selector::class("overview-number").variant("front"),
            Declarations::new().text(FG),
        )
        .rule(
            Selector::class("overview-new"),
            Declarations::new()
                .fill(COLOR_BACKGROUND)
                .radius(RADIUS_CARD),
        )
        .rule(
            Selector::class("overview-new").on(State::Hover),
            Declarations::new().fill(COLOR_SURFACE_HOVER).text(FG),
        )
        .rule(
            Selector::class("overview-hover-ring"),
            Declarations::new().border(BORDER_WIDTH, COLOR_TEXT_MUTED),
        )
        .rule(
            Selector::class("overview-bar-backdrop"),
            Declarations::new().fill(COLOR_BACKGROUND),
        )
}
