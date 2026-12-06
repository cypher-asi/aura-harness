//! The kit's default theme: a night palette, spacing and sizes in
//! terminal cells (one unit a cell), the standard motion, and every
//! component's default rules. An app extends it ([`zui::Theme::extend`])
//! with its own tokens (pixels for a GPU window, its palette) and rules.

use crate::components;
use std::time::Duration;
use zui::geom::{Color, Point};
use zui::motion::Easing;
use zui::style::token::*;
use zui::style::{Family, Shadow, StyleSheet, TextStyle, Theme, TokenValue, Tokens, Weight};

/// A text style of `size` in `family`.
const fn text(size: f32, family: Family, weight: Weight, caps: bool) -> TokenValue {
    TokenValue::Type(TextStyle {
        size,
        line: 1.0,
        family,
        weight,
        caps,
    })
}

/// The default tokens.
#[must_use]
pub fn tokens() -> Tokens {
    let mut tokens = colors();
    tokens.extend(&sizes());
    tokens.extend(&motion());
    tokens
}

/// The night palette.
fn colors() -> Tokens {
    let color = |r, g, b| TokenValue::Color(Color::rgb(r, g, b));
    Tokens::new()
        .with(COLOR_BACKGROUND, color(16, 16, 20))
        .with(COLOR_SURFACE, color(26, 26, 32))
        .with(COLOR_SURFACE_HOVER, color(40, 40, 48))
        .with(COLOR_TEXT, color(220, 220, 225))
        .with(COLOR_TEXT_MUTED, color(140, 140, 150))
        .with(COLOR_TEXT_FAINT, color(80, 80, 90))
        .with(COLOR_ACCENT, color(120, 170, 255))
        .with(COLOR_ON_ACCENT, color(10, 10, 14))
        .with(COLOR_BORDER, color(60, 60, 70))
        .with(COLOR_SUCCESS, color(110, 200, 120))
        .with(COLOR_WARNING, color(230, 180, 80))
        .with(COLOR_ERROR, color(230, 90, 90))
        .with(COLOR_SELECTION, color(50, 60, 90))
        .with(COLOR_ON_SELECTION, color(235, 235, 240))
}

/// Spacing, radii, sizes, the type scale and shadows, in cells.
fn sizes() -> Tokens {
    let length = TokenValue::Length;
    Tokens::new()
        .with(SPACE_XS, length(0.0))
        .with(SPACE_S, length(1.0))
        .with(SPACE_M, length(2.0))
        .with(SPACE_L, length(4.0))
        .with(RADIUS_BUTTON, length(0.0))
        .with(RADIUS_CARD, length(0.0))
        .with(BORDER_WIDTH, length(1.0))
        .with(SIZE_ICON, length(2.0))
        .with(SIZE_ICON_BUTTON, length(2.0))
        .with(SIZE_ROW, length(1.0))
        .with(SIZE_INPUT, length(1.0))
        .with(SIZE_MENU_MIN_WIDTH, length(24.0))
        .with(TYPE_BODY, text(1.0, Family::Mono, Weight::Regular, false))
        .with(TYPE_LABEL, text(1.0, Family::Mono, Weight::Regular, false))
        .with(TYPE_HEADING, text(1.0, Family::Mono, Weight::Regular, true))
        .with(TYPE_CODE, text(1.0, Family::Mono, Weight::Regular, false))
        .with(TYPE_PROSE, text(1.0, Family::Sans, Weight::Regular, false))
        .with(
            SHADOW_POPUP,
            TokenValue::Shadow(Shadow {
                offset: Point::new(0.0, 0.0),
                blur: 0.0,
                color: Color::TRANSPARENT,
            }),
        )
}

/// Durations and easings: the standard motion is the fold's.
fn motion() -> Tokens {
    Tokens::new()
        .with(
            DURATION_FOLD,
            TokenValue::Duration(Duration::from_millis(150)),
        )
        .with(
            DURATION_COPIED,
            TokenValue::Duration(Duration::from_secs(2)),
        )
        .with(
            DURATION_TOOLTIP_DELAY,
            TokenValue::Duration(Duration::from_millis(500)),
        )
        .with(EASING_STANDARD, TokenValue::Easing(Easing::CubicOut))
}

/// Every component's default rules, in the kit's order.
#[must_use]
pub fn sheet() -> StyleSheet {
    let mut sheet = StyleSheet::new();
    for rules in components::RULES {
        sheet.extend(&rules());
    }
    sheet
}

/// The kit's default theme.
#[must_use]
pub fn theme() -> Theme {
    Theme::new("zui", tokens(), sheet())
}
