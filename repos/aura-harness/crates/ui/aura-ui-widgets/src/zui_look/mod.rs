//! zui in the terminal: the app's zui theme, from an aura [`Theme`], and
//! the cell painter that draws a zui display list into a ratatui
//! [`Buffer`] ([`cells::paint`]).
//!
//! A zui theme holds RGBA colours. A terminal theme may name colours the
//! terminal picks (`Gray`, an index), so [`TermColors`] keeps each role's
//! own colour and the painter writes that back rather than the RGB it
//! stood for, and the terminal shows exactly what it did before.

mod border;
pub mod cell_lines;
pub mod cells;
mod colors;
pub mod frame;
pub mod lines;
pub mod regions;

pub use border::Stroke;
pub use colors::TermColors;
pub use regions::{CellRun, RunKind};

use crate::themes::{Theme, ThemeColors};
use ratatui::style::Color as TermColor;
use zui::kit::aura::Palette;
use zui::style::{TokenValue, Tokens};
use zui::Color;

/// The Aura palette's roles in `colors`' terminal colours: the one place
/// the terminal says which of its colours fills which role. The Aura
/// theme ([`Palette::roles`]) gives each role its token.
#[must_use]
pub const fn palette(colors: &ThemeColors) -> Palette<TermColor> {
    Palette {
        background: colors.background,
        surface: colors.surface,
        hover: colors.surface_hover,
        selected: colors.selection,
        line: colors.faint,
        text_strong: colors.on_selection,
        text: colors.text,
        text_secondary: colors.list_primary,
        text_muted: colors.muted,
        text_faint: colors.faint,
        accent: colors.success,
        on_accent: colors.background,
        success: colors.success,
        warning: colors.warning,
        error: colors.error,
    }
}

/// The colour tokens of `theme`, each a terminal colour stands for. A
/// colour the theme leaves to the terminal (`Reset`) is left out.
#[must_use]
pub fn colors(theme: &Theme) -> Tokens {
    palette(&theme.colors)
        .roles()
        .into_iter()
        .filter_map(|(token, color)| Some((token, rgb(color)?)))
        .fold(Tokens::new(), |tokens, (token, color)| {
            tokens.with(token, TokenValue::Color(color))
        })
}

/// The zui theme of `theme`: the Aura theme (`zui::kit::aura`), the
/// kit's rules over the style guide's sizes and motion, in `theme`'s
/// colours. A colour the theme leaves to the terminal (`Reset`) keeps
/// Aura's.
#[must_use]
pub fn theme(theme: &Theme) -> zui::Theme {
    zui::kit::aura::theme().extend(
        theme.name.clone(),
        &colors(theme),
        &zui::StyleSheet::new(),
    )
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
