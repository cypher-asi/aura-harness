//! The text area's default rules: body text, the selection's and a find
//! match's colours, an accent block caret, faint words for the placeholder,
//! and widgets in the accent.

use crate::style::token::*;
use crate::style::{Declarations as D, Selector as S, State, StyleSheet};

/// The text area's root class.
pub const CLASS: &str = "text-area";
/// The class of each visual row.
pub const LINE: &str = "text-area-line";
/// The class of selected text.
pub const SELECTION: &str = "text-area-selection";
/// The class of a find match.
pub const FIND_MATCH: &str = "text-area-find";
/// The class every widget has besides its own.
pub const WIDGET: &str = "text-area-widget";
/// The caret's class: a block over the char at the caret.
pub const CARET: &str = "text-area-caret";
/// The variant of an empty area, showing its placeholder's words.
pub const PLACEHOLDER: &str = "placeholder";

/// The `text-area` rules.
#[must_use]
pub fn rules() -> StyleSheet {
    StyleSheet::new()
        .rule(
            S::class(CLASS),
            D::new().text(COLOR_TEXT).type_style(TYPE_BODY),
        )
        .rule(
            S::class(CLASS).variant(PLACEHOLDER),
            D::new().text(COLOR_TEXT_FAINT),
        )
        .rule(
            S::class(CLASS).on(State::Disabled),
            D::new().text(COLOR_TEXT_FAINT),
        )
        .rule(
            S::class(SELECTION),
            D::new().fill(COLOR_SELECTION).text(COLOR_ON_SELECTION),
        )
        .rule(S::class(FIND_MATCH), D::new().fill(COLOR_SURFACE_HOVER))
        .rule(S::class(WIDGET), D::new().text(COLOR_ACCENT))
        .rule(
            S::class(CARET),
            D::new().fill(COLOR_ACCENT).text(COLOR_ON_ACCENT),
        )
}
