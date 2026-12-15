//! Aura's sizes, type and motion (`docs/styleguide.md`, sections 5 to
//! 8): in terminal cells for the theme itself, and in pixels for a
//! window that lays out on a grid of columns ([`window_lengths`],
//! [`type_scale`]).

use crate::geom::{Color, Point};
use crate::motion::Easing;
use crate::style::token::*;
use crate::style::{Family, Shadow, TextStyle, TokenValue, Tokens, Weight};
use std::time::Duration;

/// The interface face (`font.mono`): the grid, labels, tabs, code.
pub const FONT_MONO: &str = "Geist Mono";
/// The body face (`font.sans`): prose and the names of list items.
pub const FONT_SANS: &str = "Inter";

/// The corners of buttons, icon boxes, popups, menus and cards, in
/// pixels (`radius`).
pub const RADIUS: f32 = 3.0;
/// The corners of a panel's outline, in pixels (`radius.panel`).
pub const RADIUS_PANEL: f32 = 4.0;
/// The narrowest menu card, in columns: 24 inside and its frame's two
/// (`size.menu-min`).
pub const MENU_MIN_COLUMNS: f32 = 26.0;

/// The one curve: 150 ms on cubic ease-out (`duration.fold`).
pub const FOLD: Duration = Duration::from_millis(150);
/// Hover before a tooltip shows: four folds (`duration.tooltip-delay`).
pub const TOOLTIP_DELAY: Duration = Duration::from_millis(600);
/// How long a copy button shows its check (`duration.copied`).
pub const COPIED: Duration = Duration::from_secs(2);

/// A text style's size and line height, as a multiple of the size.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct TextSize {
    pub size: f32,
    pub line: f32,
}

impl TextSize {
    /// One cell: a terminal's only size.
    pub const CELL: Self = Self {
        size: 1.0,
        line: 1.0,
    };
}

/// The steps of Aura's type scale. Every step is regular: nothing is
/// bold.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct TypeScale {
    /// `type.label`: tabs, titles, buttons, menus and code
    pub label: TextSize,
    /// `type.ui`: the grid and the content set in it
    pub ui: TextSize,
    /// `type.prose`: chat messages
    pub prose: TextSize,
}

impl TypeScale {
    /// The scale on a terminal's grid: every step a cell.
    pub const CELLS: Self = Self {
        label: TextSize::CELL,
        ui: TextSize::CELL,
        prose: TextSize::CELL,
    };
}

/// A text style of `size` in `family`, regular.
const fn text(size: TextSize, family: Family, caps: bool) -> TokenValue {
    TokenValue::Type(TextStyle {
        size: size.size,
        line: size.line,
        family,
        weight: Weight::Regular,
        caps,
    })
}

/// The type tokens of `scale`: labels, headings (in capitals) and code
/// in the interface face; body and prose in the body face.
#[must_use]
pub fn type_scale(scale: &TypeScale) -> Tokens {
    Tokens::new()
        .with(TYPE_LABEL, text(scale.label, Family::Mono, false))
        .with(TYPE_HEADING, text(scale.label, Family::Mono, true))
        .with(TYPE_CODE, text(scale.label, Family::Mono, false))
        .with(TYPE_BODY, text(scale.ui, Family::Sans, false))
        .with(TYPE_PROSE, text(scale.prose, Family::Sans, false))
}

/// Spacing, corners and the narrowest menu in a window whose columns are
/// `column` pixels wide: half steps aside, spacing is counted in columns.
#[must_use]
pub fn window_lengths(column: f32) -> Tokens {
    let length = TokenValue::Length;
    Tokens::new()
        .with(SPACE_XS, length(0.0))
        .with(SPACE_S, length(column))
        .with(SPACE_M, length(column * 2.0))
        .with(SPACE_L, length(column * 4.0))
        .with(RADIUS_BUTTON, length(RADIUS))
        .with(RADIUS_CARD, length(RADIUS))
        .with(SIZE_MENU_MIN_WIDTH, length(column * MENU_MIN_COLUMNS))
}

/// Spacing, sizes and corners in cells. A cell cannot be rounded, so
/// the corners are square; an icon is two columns.
pub(super) fn cells() -> Tokens {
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
        .with(SIZE_MENU_MIN_WIDTH, length(MENU_MIN_COLUMNS))
        .with(
            SHADOW_POPUP,
            TokenValue::Shadow(Shadow {
                offset: Point::new(0.0, 0.0),
                blur: 0.0,
                color: Color::TRANSPARENT,
            }),
        )
}

/// The motion: every fold on the one curve, the tooltip's wait and the
/// copy button's check. Only colour, fills and positions move.
pub(super) fn motion() -> Tokens {
    Tokens::new()
        .with(DURATION_FOLD, TokenValue::Duration(FOLD))
        .with(EASING_STANDARD, TokenValue::Easing(Easing::CubicOut))
        .with(DURATION_TOOLTIP_DELAY, TokenValue::Duration(TOOLTIP_DELAY))
        .with(DURATION_COPIED, TokenValue::Duration(COPIED))
}
