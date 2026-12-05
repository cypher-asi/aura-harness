//! zui in the terminal: the app's zui theme, from an aura [`Theme`], and
//! the cell painter that draws a zui display list into a ratatui
//! [`Buffer`] ([`cells::paint`]).
//!
//! A zui theme holds RGBA colours. A terminal theme may name colours the
//! terminal picks (`Gray`, an index), so [`TermColors`] keeps each role's
//! own colour and the painter writes that back rather than the RGB it
//! stood for, and the terminal shows exactly what it did before.

pub mod cells;

use crate::themes::Theme;
use ratatui::style::Color as TermColor;
use zui::style::token::{
    COLOR_ACCENT, COLOR_BACKGROUND, COLOR_BORDER, COLOR_ERROR, COLOR_ON_ACCENT, COLOR_ON_SELECTION,
    COLOR_SELECTION, COLOR_SUCCESS, COLOR_SURFACE, COLOR_SURFACE_HOVER, COLOR_TEXT,
    COLOR_TEXT_FAINT, COLOR_TEXT_MUTED, COLOR_WARNING,
};
use zui::style::{Token, TokenValue, Tokens};
use zui::Color;

/// The colour roles and the aura theme colour each is set from.
fn roles(theme: &Theme) -> [(Token, TermColor); 14] {
    let c = &theme.colors;
    [
        (COLOR_BACKGROUND, c.background),
        (COLOR_SURFACE, c.surface),
        (COLOR_SURFACE_HOVER, c.surface_hover),
        (COLOR_TEXT, c.list_primary),
        (COLOR_TEXT_MUTED, c.muted),
        (COLOR_TEXT_FAINT, c.faint),
        (COLOR_ACCENT, c.success),
        (COLOR_ON_ACCENT, c.background),
        (COLOR_BORDER, c.faint),
        (COLOR_SUCCESS, c.success),
        (COLOR_WARNING, c.warning),
        (COLOR_ERROR, c.error),
        (COLOR_SELECTION, c.selection),
        (COLOR_ON_SELECTION, c.on_selection),
    ]
}

/// The zui theme of `theme`: the kit's rules and default tokens, the
/// design system's sizes and motion ([`aura_ui::zui_look::tokens`]) and
/// `theme`'s colours. A colour the theme leaves to the terminal
/// (`Reset`) keeps the kit's.
#[must_use]
pub fn theme(theme: &Theme) -> zui::Theme {
    let mut tokens: Tokens = aura_ui::zui_look::tokens();
    for (token, color) in roles(theme) {
        if let Some(rgb) = rgb(color) {
            tokens.set(token, TokenValue::Color(rgb));
        }
    }
    zui_kit::theme::theme().extend(theme.name.clone(), &tokens, &zui::StyleSheet::new())
}

/// The terminal colours of a theme's roles, by the RGBA each became.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct TermColors {
    by_rgb: Vec<(Color, TermColor)>,
}

impl TermColors {
    /// The roles of `theme`.
    #[must_use]
    pub fn of(theme: &Theme) -> Self {
        let by_rgb = roles(theme)
            .into_iter()
            .filter_map(|(_, color)| Some((rgb(color)?, color)))
            .collect();
        Self { by_rgb }
    }

    /// The terminal colour `color` stands for: a role's own, else the
    /// RGB itself.
    #[must_use]
    pub fn term(&self, color: Color) -> TermColor {
        let opaque = Color { a: 255, ..color };
        self.by_rgb
            .iter()
            .find(|(rgb, _)| *rgb == opaque)
            .map_or(TermColor::Rgb(color.r, color.g, color.b), |(_, term)| *term)
    }
}

/// `color` as RGB, as xterm's palette shows it; `None` for `Reset`.
#[must_use]
pub fn rgb(color: TermColor) -> Option<Color> {
    let index = match color {
        TermColor::Reset => return None,
        TermColor::Rgb(r, g, b) => return Some(Color::rgb(r, g, b)),
        TermColor::Indexed(i) => i,
        named => named_index(named),
    };
    Some(indexed(index))
}

/// The palette index of a named colour.
fn named_index(color: TermColor) -> u8 {
    const NAMED: [TermColor; 16] = [
        TermColor::Black,
        TermColor::Red,
        TermColor::Green,
        TermColor::Yellow,
        TermColor::Blue,
        TermColor::Magenta,
        TermColor::Cyan,
        TermColor::Gray,
        TermColor::DarkGray,
        TermColor::LightRed,
        TermColor::LightGreen,
        TermColor::LightYellow,
        TermColor::LightBlue,
        TermColor::LightMagenta,
        TermColor::LightCyan,
        TermColor::White,
    ];
    let found = NAMED.iter().position(|named| *named == color).unwrap_or(15);
    u8::try_from(found).unwrap_or(15)
}

/// The xterm 256-colour palette's colour `i`.
fn indexed(i: u8) -> Color {
    const BASE: [(u8, u8, u8); 16] = [
        (0x00, 0x00, 0x00),
        (0xcd, 0x31, 0x31),
        (0x00, 0xcd, 0x00),
        (0xe5, 0xe5, 0x10),
        (0x24, 0x72, 0xc8),
        (0xbc, 0x3f, 0xbc),
        (0x11, 0xa8, 0xcd),
        (0xcc, 0xcc, 0xcc),
        (0x76, 0x76, 0x76),
        (0xf1, 0x4c, 0x4c),
        (0x00, 0xff, 0x00),
        (0xf5, 0xf5, 0x43),
        (0x3b, 0x8e, 0xea),
        (0xd6, 0x70, 0xd6),
        (0x29, 0xb8, 0xdb),
        (0xff, 0xff, 0xff),
    ];
    const LEVELS: [u8; 6] = [0, 95, 135, 175, 215, 255];
    match i {
        0..=15 => {
            let (r, g, b) = BASE.get(usize::from(i)).copied().unwrap_or_default();
            Color::rgb(r, g, b)
        }
        16..=231 => {
            let n = usize::from(i - 16);
            let level = |k: usize| LEVELS.get(k % 6).copied().unwrap_or(0);
            Color::rgb(level(n / 36), level(n / 6), level(n))
        }
        _ => {
            let v = 8 + 10 * (i - 232);
            Color::rgb(v, v, v)
        }
    }
}

#[cfg(test)]
mod tests;
