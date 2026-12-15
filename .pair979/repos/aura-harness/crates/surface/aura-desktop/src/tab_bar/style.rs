//! The title bar's look: its tokens, from the window's palette and font,
//! and its rules.
//!
//! Every box is unfilled and its ink muted until the pointer is over it,
//! when it fills with the hover colour, rounded for an icon box and
//! square for a numbered tab, and its ink brightens. The tab in front is
//! filled with the selection colour and underlined in the accent, a
//! stroke thick; a tab at work carries a round accent dot in its top
//! right corner. The overview box is filled as the front tab while the
//! overview is open.

use super::box_height;
use crate::grid::{Metrics, Palette};
use crate::shapes::icon::line_width;
use crate::zui_paint::zui_color;
use zui::style::token::{
    BORDER_WIDTH, COLOR_ACCENT, COLOR_SELECTION, COLOR_SURFACE_HOVER, COLOR_TEXT_MUTED,
    RADIUS_BUTTON, TYPE_LABEL,
};
use zui::style::{Declarations, Selector, StyleSheet, TextAlign, Token, TokenValue, Tokens};
use zui::State;

/// The page's ink: what a lit box's glyph and the brand are drawn in.
pub const FG: Token = Token::new("aura.color.fg");
/// The title's ink: the page's ink toward the muted one.
pub const TITLE: Token = Token::new("aura.color.bar-title");
/// The side of the busy dot, and its corners' radius.
pub const BUSY_DOT: Token = Token::new("aura.size.busy-dot");
pub const BUSY_DOT_RADIUS: Token = Token::new("aura.radius.busy-dot");

/// The bar's tokens for `palette` at `metrics`.
#[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
pub fn tokens(palette: &Palette, metrics: &Metrics) -> Tokens {
    let line = line_width(metrics);
    let dot = (box_height(metrics) / 6.0).round().max(2.0 * line);
    // Half of a few pixels, cut to a whole one, as the dot always was.
    let radius = f32::from((dot / 2.0) as u8);
    Tokens::new()
        .with(FG, zui_color(palette.fg))
        .with(TITLE, zui_color(palette.fg.mix(palette.muted, 0.4)))
        .with(BUSY_DOT, TokenValue::Length(dot))
        .with(BUSY_DOT_RADIUS, TokenValue::Length(radius))
}

/// A lit box: filled with `fill`, its ink the page's.
fn lit(fill: Token) -> Declarations {
    Declarations::new().fill(fill).text(FG)
}

/// The bar's rules.
pub fn rules() -> StyleSheet {
    let mut sheet = text_rules();
    sheet.extend(&tab_rules());
    sheet.extend(&box_rules());
    sheet
}

/// The bar's words: the brand, the title and the tabs' numbers.
fn text_rules() -> StyleSheet {
    StyleSheet::new()
        .rule(
            Selector::class("title-bar"),
            Declarations::new()
                .type_style(TYPE_LABEL)
                .text(COLOR_TEXT_MUTED),
        )
        .rule(Selector::class("title-brand"), Declarations::new().text(FG))
        .rule(
            Selector::class("title-text"),
            Declarations::new()
                .text(TITLE)
                .text_align(TextAlign::Center),
        )
        .rule(
            Selector::class("title-label"),
            Declarations::new().text_align(TextAlign::Center),
        )
}

/// The numbered tabs, their underline and their busy dot.
fn tab_rules() -> StyleSheet {
    let mut corner = Declarations::new();
    corner.padding[0] = Some(BORDER_WIDTH.into());
    corner.padding[1] = Some(BORDER_WIDTH.into());
    StyleSheet::new()
        .rule(
            Selector::class("title-tab").on(State::Hover),
            lit(COLOR_SURFACE_HOVER),
        )
        .rule(
            Selector::class("title-tab").variant("front"),
            lit(COLOR_SELECTION),
        )
        .rule(
            Selector::class("title-underline"),
            Declarations::new().fill(COLOR_ACCENT).height(BORDER_WIDTH),
        )
        .rule(Selector::class("title-dot-corner"), corner)
        .rule(
            Selector::class("title-dot"),
            Declarations::new()
                .fill(COLOR_ACCENT)
                .width(BUSY_DOT)
                .height(BUSY_DOT)
                .radius(BUSY_DOT_RADIUS),
        )
}

/// The icon boxes.
fn box_rules() -> StyleSheet {
    StyleSheet::new()
        .rule(
            Selector::class("title-box"),
            Declarations::new().radius(RADIUS_BUTTON),
        )
        .rule(
            Selector::class("title-box").on(State::Hover),
            lit(COLOR_SURFACE_HOVER),
        )
        .rule(
            Selector::class("title-box").on(State::Open),
            lit(COLOR_SELECTION),
        )
}
