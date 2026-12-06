//! The release feed's rules: an entry is a card that lights under the
//! pointer and when picked, its tag in its tone's colour, its title in
//! the text colour, its date, summary and meta muted or faint.
//!
//! An entry has the list row's inset each side and a blank row after
//! it. Every tag is [`TAG_COLUMNS`] wide, the indent under it as wide,
//! so the title, summary and meta start in one column.

use super::TAG_COLUMNS;
use zui::style::token::*;
use zui::style::{Declarations as D, Selector as S, State, StyleSheet};

/// [`TAG_COLUMNS`] as a zui length, in cells.
fn tag_width() -> f32 {
    f32::from(u16::try_from(TAG_COLUMNS).unwrap_or(u16::MAX))
}

/// The `release-*` rules.
#[must_use]
pub fn rules() -> StyleSheet {
    let mut sheet = entry_rules();
    sheet.extend(&tag_rules());
    sheet
}

/// A tag: [`TAG_COLUMNS`] wide, its label in its tone's colour.
fn tag_rules() -> StyleSheet {
    let tones = [
        ("accent", COLOR_ACCENT),
        ("error", COLOR_ERROR),
        ("warning", COLOR_WARNING),
        ("muted", COLOR_TEXT_MUTED),
    ];
    tones.into_iter().fold(
        StyleSheet::new().rule(
            S::class("release-tag"),
            D::new().width(tag_width()).type_style(TYPE_LABEL),
        ),
        |sheet, (variant, color)| {
            sheet.rule(
                S::class("release-tag").variant(variant),
                D::new().text(color),
            )
        },
    )
}

/// An entry, its lines and the page's own notes.
fn entry_rules() -> StyleSheet {
    StyleSheet::new()
        .rule(S::class("release-feed"), D::new().gap(SIZE_ROW))
        .rule(
            S::class("release-entry"),
            D::new()
                .text(COLOR_TEXT)
                .padding_x(SPACE_S)
                .type_style(TYPE_BODY),
        )
        .rule(
            S::class("release-entry").on(State::Hover),
            D::new().fill(COLOR_SURFACE),
        )
        .rule(
            S::class("release-entry").on(State::Selected),
            D::new().fill(COLOR_SURFACE_HOVER),
        )
        .rule(S::class("release-line"), D::new().gap(SPACE_S))
        .rule(S::class("release-indent"), D::new().width(tag_width()))
        .rule(S::class("release-title"), D::new().text(COLOR_TEXT))
        .rule(S::class("release-date"), D::new().text(COLOR_TEXT_FAINT))
        .rule(S::class("release-summary"), D::new().text(COLOR_TEXT_MUTED))
        .rule(
            S::class("release-meta"),
            D::new().text(COLOR_TEXT_FAINT).type_style(TYPE_LABEL),
        )
        .rule(
            S::class("release-note"),
            D::new().text(COLOR_TEXT_MUTED).padding_x(SPACE_S),
        )
        .rule(
            S::class("release-note").variant("error"),
            D::new().text(COLOR_ERROR),
        )
}
