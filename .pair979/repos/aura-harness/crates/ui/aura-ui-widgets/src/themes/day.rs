//! The day theme: dark text on a near-white page, with the cyber theme's
//! roles and a darker teal accent that stays readable on white.
//!
//! # Palette
//!
//! | Color       | Hex Code | Usage                                    |
//! |-------------|----------|------------------------------------------|
//! | Teal        | #008573  | The accent: status, the selected tab     |
//! | Red         | #c02834  | Failures                                 |
//! | Ink         | #111111  | The user's words, text on a selection    |
//! | Charcoal    | #222222  | The chat: replies, titles over it        |
//! | Graphite    | #444444  | Lists and side panels: what an item is   |
//! | Gray        | #6e6e6e  | What is said about it, and meta          |
//! | Pale gray   | #c4c4c4  | Chrome: borders, rules, guides           |
//! | Paper       | #f7f7f7  | Background, around a dialog too          |
//! | Mist        | #ececec  | List cell, the user's messages, code     |
//! | Cloud       | #e4e4e4  | List cell under the pointer              |
//! | Silver      | #d8d8d8  | Selected row, active tab                 |
//! | Violet      | #8b00b3  | Code keywords only                       |

use super::{BorderStyle, Theme, ThemeColors};
use aura_ui::ThemeMode;
use ratatui::style::Color;

/// Teal - the accent on a light page (#008573)
pub const DAY_ACCENT: Color = Color::Rgb(0, 133, 115);

/// Paper - the day background (#f7f7f7)
pub const PAPER: Color = Color::Rgb(247, 247, 247);

const INK: Color = Color::Rgb(17, 17, 17);
const CHARCOAL: Color = Color::Rgb(34, 34, 34);
const GRAPHITE: Color = Color::Rgb(68, 68, 68);
const GRAY: Color = Color::Rgb(110, 110, 110);
const PALE_GRAY: Color = Color::Rgb(196, 196, 196);
const MIST: Color = Color::Rgb(236, 236, 236);
const CLOUD: Color = Color::Rgb(228, 228, 228);
const SILVER: Color = Color::Rgb(216, 216, 216);
const RED: Color = Color::Rgb(192, 40, 52);
const VIOLET: Color = Color::Rgb(139, 0, 179);

/// Create the day theme.
///
/// The night theme's tiers turned over: the chat is the darkest text
/// after the user's own words, a list's name a step lighter, its meta a
/// step lighter again, and chrome a pale gray that frames without
/// competing. Fills are light grays a few steps under the page.
#[must_use]
pub fn day_theme() -> Theme {
    Theme {
        name: "day".to_string(),
        mode: ThemeMode::Day,
        colors: ThemeColors {
            background: PAPER,
            foreground: INK,
            text: CHARCOAL,
            primary: INK,
            secondary: GRAY,
            success: DAY_ACCENT,
            warning: DAY_ACCENT,
            error: RED,
            pending: INK,
            muted: GRAY,
            faint: PALE_GRAY,
            surface: MIST,
            surface_hover: CLOUD,
            selection: SILVER,
            on_selection: INK,
            on_text_selection: super::JET,
            list_primary: GRAPHITE,
            list_secondary: GRAY,
            syntax_keyword: VIOLET,
        },
        border_style: BorderStyle::Rounded,
        panel_borders: true,
        borders: aura_ui::PanelBorders::all(true),
        tab_style: aura_ui::TabStyle::Full,
        body_bottom_rule: false,
        show_icons: true,
        animate_spinners: true,
        show_timestamps: true,
    }
}
