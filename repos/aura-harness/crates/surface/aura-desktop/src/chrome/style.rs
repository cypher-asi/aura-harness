//! The panel bars' look: their rules over the window theme's colours.
//!
//! A title sits in a faint outline in the content gray, or, on an
//! agent's header, with no box in the `on_accent` ink. A labelled tab is
//! shaded under the pointer unless shown, lined as the tab style says
//! (the whole outline, its bottom stroke, or nothing) with the accent
//! over the share of it the swipe covers; its label is muted, in the
//! content gray once shown, or in the accent when there are no lines to
//! mark it. An icon box has no border: filled with its corners rounded
//! under the pointer, its ink brighter then, in the accent while it is
//! on. The PLAN box is lined faintly and shaded under the pointer. The
//! info at a bar's far right is in the terminal face (`TYPE_CODE`) in
//! the colour the terminal UI gives it: the secondary gray for a count or
//! fact (`design::header_fact`), a status's own colour for a status.
//!
//! An agent's header bar is filled with the accent and drawn in the
//! theme of the palette on its accent (`quads::accent_palette`), so
//! every rule here serves both.

use crate::grid::{Metrics, Palette};
use crate::tab_bar::style::FG;
use zui::style::token::{
    BORDER_WIDTH, COLOR_ACCENT, COLOR_ON_ACCENT, COLOR_SURFACE_HOVER, COLOR_TEXT, COLOR_TEXT_FAINT,
    COLOR_TEXT_MUTED, RADIUS_BUTTON, TYPE_CODE, TYPE_LABEL,
};
use zui::style::{Declarations, Selector, StyleSheet, TextAlign, Tokens};
use zui::State;

/// A panel bar's title box. Named apart from the kit panel's own title
/// (`zui::kit::panel::TITLE`, `panel-title`), so neither's rules reach
/// the other's nodes.
pub const TITLE: &str = "panel-bar-title";
/// A panel bar's title words.
pub const TITLE_TEXT: &str = "panel-bar-title-text";

/// The bars' tokens: the window theme's serve them all.
pub fn tokens(_: &Palette, _: &Metrics) -> Tokens {
    Tokens::new()
}

/// The bars' rules.
pub fn rules() -> StyleSheet {
    let mut sheet = text_rules();
    sheet.extend(&tab_rules());
    sheet.extend(&box_rules());
    sheet
}

/// Words on the bars: titles, labels, the info.
fn text_rules() -> StyleSheet {
    let label = || {
        Declarations::new()
            .type_style(TYPE_LABEL)
            .text(COLOR_TEXT_MUTED)
            .text_align(TextAlign::Center)
    };
    StyleSheet::new()
        .rule(Selector::class("panel-bar"), label())
        .rule(Selector::class(TITLE_TEXT), label().text(COLOR_TEXT))
        .rule(
            Selector::class(TITLE_TEXT).variant("header"),
            Declarations::new().text(COLOR_ON_ACCENT),
        )
        .rule(
            // A count or fact at the bar's far right: secondary terminal
            // text (`design::header_fact`), in its own colour.
            Selector::class("panel-info"),
            label().type_style(TYPE_CODE).text_align(TextAlign::End),
        )
        .rule(
            Selector::class("panel-info").variant("header"),
            Declarations::new().text(COLOR_ON_ACCENT),
        )
        .rule(Selector::class("panel-tab-label"), label())
        .rule(
            Selector::class("panel-tab-label").on(State::Selected),
            Declarations::new().text(COLOR_TEXT),
        )
        .rule(
            Selector::class("panel-tab-label")
                .variant("borderless")
                .on(State::Selected),
            Declarations::new().text(COLOR_ACCENT),
        )
}

/// The labelled tabs and the PLAN box, their lines and the accent.
fn tab_rules() -> StyleSheet {
    let faint = || Declarations::new().border(BORDER_WIDTH, COLOR_TEXT_FAINT);
    StyleSheet::new()
        .rule(
            Selector::class("panel-header-fill"),
            Declarations::new().fill(COLOR_ACCENT),
        )
        .rule(Selector::class(TITLE).variant("boxed"), faint())
        .rule(Selector::class("panel-tab").variant("full"), faint())
        .rule(
            Selector::class("panel-tab").on(State::Hover),
            Declarations::new().fill(COLOR_SURFACE_HOVER),
        )
        .rule(
            Selector::class("panel-tab-rule"),
            Declarations::new().fill(COLOR_TEXT_FAINT),
        )
        .rule(
            Selector::class("panel-tab-accent"),
            Declarations::new().fill(COLOR_ACCENT),
        )
}

/// The icon boxes: close, expand, `*` and the icon tabs.
fn box_rules() -> StyleSheet {
    StyleSheet::new()
        .rule(
            Selector::class("panel-icon-box").on(State::Hover),
            Declarations::new()
                .fill(COLOR_SURFACE_HOVER)
                .radius(RADIUS_BUTTON),
        )
        .rule(
            Selector::class("panel-icon"),
            Declarations::new()
                .type_style(TYPE_LABEL)
                .text(COLOR_TEXT_MUTED)
                .text_align(TextAlign::Center),
        )
        .rule(
            Selector::class("panel-icon").on(State::Hover),
            Declarations::new().text(FG),
        )
        .rule(
            Selector::class("panel-icon").on(State::Selected),
            Declarations::new().text(COLOR_ACCENT),
        )
}
