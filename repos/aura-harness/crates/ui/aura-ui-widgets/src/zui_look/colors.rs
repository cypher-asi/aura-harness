//! [`TermColors`]: the terminal colour each zui colour of a display list
//! stands for, so the cells show exactly the colours they did before.
//!
//! A zui colour is RGBA; a terminal's may be a colour the terminal picks
//! (`Gray`, an index) or its own default (`Reset`). The theme's roles
//! are kept by the RGB each became ([`TermColors::of`]); every other
//! colour a display list for the cells is made with is given a colour
//! of its own ([`TermColors::color`]), unique even where two terminal
//! colours look alike, and painted back as itself.

use super::{palette, rgb};
use crate::themes::Theme;
use ratatui::style::Color as TermColor;
use zui::Color;

/// What `Reset`, the terminal's own colour, is in a display list: no
/// RGB stands for it.
const RESET: Color = Color::rgba(0, 0, 0, 0);

/// The terminal colours of a display list's colours.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct TermColors {
    by_rgb: Vec<(Color, TermColor)>,
}

impl TermColors {
    /// The roles of `theme`, by the RGB each became.
    #[must_use]
    pub fn of(theme: &Theme) -> Self {
        let by_rgb = palette(&theme.colors)
            .roles()
            .into_iter()
            .filter_map(|(_, color)| Some((rgb(color)?, color)))
            .collect();
        Self { by_rgb }
    }

    /// The zui colour standing for `term`: the one it has already, else
    /// its RGB, made unique by its alpha if another terminal colour has
    /// that RGB.
    pub fn color(&mut self, term: TermColor) -> Color {
        if let Some((color, _)) = self.by_rgb.iter().find(|(_, held)| *held == term) {
            return *color;
        }
        let mut color = rgb(term).unwrap_or(RESET);
        while self.by_rgb.iter().any(|(held, _)| *held == color) && color.a > 1 {
            color.a -= 1;
        }
        self.by_rgb.push((color, term));
        color
    }

    /// The terminal colour `color` stands for: one given it, a role's
    /// own, else the RGB itself.
    #[must_use]
    pub fn term(&self, color: Color) -> TermColor {
        let find = |wanted: Color| {
            self.by_rgb
                .iter()
                .find(|(rgb, _)| *rgb == wanted)
                .map(|(_, term)| *term)
        };
        find(color)
            .or_else(|| find(Color { a: 255, ..color }))
            .unwrap_or(TermColor::Rgb(color.r, color.g, color.b))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_terminal_colour_paints_back_as_itself_even_where_two_look_alike() {
        let mut colors = TermColors::default();
        let terms = [
            TermColor::Reset,
            TermColor::Gray,
            TermColor::Indexed(7),
            TermColor::Rgb(0xcc, 0xcc, 0xcc),
            TermColor::Rgb(1, 2, 3),
        ];
        let given: Vec<Color> = terms.iter().map(|&term| colors.color(term)).collect();
        for (term, color) in terms.iter().zip(&given) {
            assert_eq!(colors.term(*color), *term);
            assert_eq!(colors.color(*term), *color, "asked again, the same");
        }
    }
}
