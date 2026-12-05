//! The terminal chrome's look: its colours, from the aura theme, and its
//! rules.
//!
//! A frame is a light line in the border's gray; a rule or a divider is
//! one side of a box, joining the frame it meets. The accent colours
//! the cells of a shown tab's lines (`accent-ink`), or is a line of its
//! own under it (`accent-rule`). The scrollbar's track is the border's line and
//! its thumb a heavy line in the muted gray. A tab's label is muted,
//! shaded under the pointer, in the text colour once shown, or in the
//! accent where no lines mark it (`lit`). A bar's buttons are muted and
//! lit on the hover fill under the pointer. A part's `ground` covers
//! what was under it with the terminal's own ground, or the hover fill
//! while the pointer is on it.

use crate::Theme;
use ratatui::style::Color;
use zui::style::token::{
    COLOR_ACCENT, COLOR_BORDER, COLOR_SURFACE_HOVER, COLOR_TEXT, COLOR_TEXT_MUTED,
};
use zui::style::{Declarations, Selector, Sides, StyleSheet, TextAlign, Token};
use zui::State;

/// The item gray: a button's label under the pointer.
const COLOR_ITEM: Token = Token::new("aura.color.item");
/// The terminal's own ground, under everything: what a cleared cell is.
const COLOR_GROUND: Token = Token::new("aura.color.ground");

/// The theme's colour of each token the rules name.
pub(super) fn colors(theme: &Theme) -> [(Token, Color); 7] {
    let c = &theme.colors;
    [
        (COLOR_BORDER, c.faint),
        (COLOR_TEXT, c.text),
        (COLOR_TEXT_MUTED, c.muted),
        (COLOR_SURFACE_HOVER, c.surface_hover),
        (COLOR_ACCENT, c.success),
        (COLOR_ITEM, c.list_primary),
        (COLOR_GROUND, Color::Reset),
    ]
}

/// A line of `sides` in `color`, `width` 1 light, 2 heavy.
fn line(color: Token, sides: Sides, width: f32) -> Declarations {
    Declarations::new().border(width, color).border_sides(sides)
}

/// Every rule of the chrome.
pub(super) fn rules() -> StyleSheet {
    let mut sheet = line_rules();
    sheet.extend(&label_rules());
    sheet
}

/// Frames, rules, dividers, the accent and the scrollbar.
fn line_rules() -> StyleSheet {
    let lines = [
        ("frame", COLOR_BORDER, Sides::ALL, 1.0),
        ("frame-open-top", COLOR_BORDER, Sides::ALL.open_top(), 1.0),
        (
            "frame-open-bottom",
            COLOR_BORDER,
            Sides::ALL.open_bottom(),
            1.0,
        ),
        (
            "frame-sides",
            COLOR_BORDER,
            Sides::ALL.open_top().open_bottom(),
            1.0,
        ),
        ("rule", COLOR_BORDER, Sides::TOP, 1.0),
        ("divider", COLOR_BORDER, Sides::LEFT, 1.0),
        ("accent-rule", COLOR_ACCENT, Sides::TOP, 1.0),
        ("scroll-track", COLOR_BORDER, Sides::LEFT, 1.0),
        ("scroll-thumb", COLOR_TEXT_MUTED, Sides::LEFT, 2.0),
    ];
    lines
        .into_iter()
        .fold(StyleSheet::new(), |sheet, (class, color, sides, width)| {
            sheet.rule(Selector::class(class), line(color, sides, width))
        })
}

/// Labels, titles, buttons and lines of text.
fn label_rules() -> StyleSheet {
    let text = |color| Declarations::new().text(color);
    StyleSheet::new()
        .rule(
            Selector::class("ground"),
            Declarations::new().fill(COLOR_GROUND),
        )
        .rule(
            Selector::class("ground").on(State::Hover),
            Declarations::new().fill(COLOR_SURFACE_HOVER),
        )
        .rule(
            Selector::class("tab"),
            text(COLOR_TEXT_MUTED).text_align(TextAlign::Center),
        )
        .rule(
            Selector::class("tab").on(State::Hover),
            Declarations::new().fill(COLOR_SURFACE_HOVER),
        )
        .rule(Selector::class("tab").on(State::Selected), text(COLOR_TEXT))
        .rule(
            Selector::class("tab").variant("lit").on(State::Selected),
            text(COLOR_ACCENT),
        )
        .rule(
            Selector::class("bar-button"),
            text(COLOR_TEXT_MUTED).text_align(TextAlign::Center),
        )
        .rule(
            Selector::class("bar-button").on(State::Hover),
            text(COLOR_ITEM).fill(COLOR_SURFACE_HOVER),
        )
        .rule(Selector::class("bar-title"), text(COLOR_TEXT))
        .rule(Selector::class("accent-ink"), text(COLOR_ACCENT))
        .rule(
            Selector::class("bar-info").variant("center"),
            Declarations::new().text_align(TextAlign::Center),
        )
        .rule(
            Selector::class("line").variant("center"),
            Declarations::new().text_align(TextAlign::Center),
        )
        .rule(
            Selector::class("line").variant("end"),
            Declarations::new().text_align(TextAlign::End),
        )
}
