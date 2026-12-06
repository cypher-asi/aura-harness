//! The billing page's rules: a blank row between sections, every row
//! inset like a list row with one column between its cells, labels,
//! dates and details muted, and each value in its tone's colour. A row
//! of the plan's buttons has no inset of its own: each zui-kit button's
//! padding puts its words where a row's text starts.

use zui::style::token::*;
use zui::style::{Declarations as D, Selector as S, StyleSheet};

/// The `billing-*` rules.
#[must_use]
pub fn rules() -> StyleSheet {
    let mut sheet = layout_rules();
    sheet.extend(&tone_rules());
    sheet
}

fn layout_rules() -> StyleSheet {
    StyleSheet::new()
        .rule(S::class("billing"), D::new().gap(SIZE_ROW))
        .rule(
            S::class("billing-row"),
            D::new()
                .gap(SPACE_S)
                .padding_x(SPACE_S)
                .text(COLOR_TEXT)
                .type_style(TYPE_BODY),
        )
        .rule(S::class("billing-plan-name"), D::new().text(COLOR_TEXT))
        .rule(S::class("billing-buttons"), D::new().gap(SPACE_S))
        .rule(
            S::class("billing-date"),
            D::new().text(COLOR_TEXT_FAINT).type_style(TYPE_LABEL),
        )
        .rule(S::class("billing-kind"), D::new().type_style(TYPE_LABEL))
}

/// Every class that takes a tone, in each tone's colour.
fn tone_rules() -> StyleSheet {
    let tones = [
        ("plain", COLOR_TEXT),
        ("muted", COLOR_TEXT_MUTED),
        ("success", COLOR_SUCCESS),
        ("warning", COLOR_WARNING),
        ("error", COLOR_ERROR),
    ];
    let classes = [
        "billing-label",
        "billing-value",
        "billing-detail",
        "billing-amount",
        "billing-kind",
        "billing-note",
    ];
    let mut sheet = StyleSheet::new();
    for class in classes {
        for (variant, color) in tones {
            sheet = sheet.rule(S::class(class).variant(variant), D::new().text(color));
        }
    }
    sheet
}
