//! The design system for the terminal UI and the desktop that paints it:
//! the shared tokens ([`aura_ui::design`]) and the color roles over the
//! theme. Components take their sizes, spacing, motion and colors from
//! here instead of naming them; `docs/design-system.md` describes them.

pub use aura_ui::design::*;

use crate::components::as_content;
use crate::themes::Theme;
use ratatui::style::{Color, Style};

/// A heading's label: item size on the content face, in the secondary
/// gray. It is drawn in capitals.
#[must_use]
pub fn heading_text(theme: &Theme) -> Style {
    as_content(theme, Style::default().fg(theme.colors.list_secondary))
}

/// An item's name or title, the list's first tier.
#[must_use]
pub fn item_text(theme: &Theme) -> Style {
    as_content(theme, Style::default().fg(theme.colors.list_primary))
}

/// An icon at rest: a row's chevron, a button's icon.
#[must_use]
pub const fn icon_color(theme: &Theme) -> Color {
    theme.colors.muted
}

/// A button at rest: its content in the muted gray, on no fill.
#[must_use]
pub fn button_text(theme: &Theme) -> Style {
    Style::default().fg(theme.colors.muted)
}

/// A button under the pointer: the item gray on the hover fill.
#[must_use]
pub fn button_hover(theme: &Theme) -> Style {
    Style::default()
        .fg(theme.colors.list_primary)
        .bg(theme.colors.surface_hover)
}

/// A button showing it worked, such as a copy button's check: the
/// accent.
#[must_use]
pub fn button_done(theme: &Theme) -> Style {
    Style::default().fg(theme.colors.success)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::components::CONTENT_MARK;

    #[test]
    fn headings_are_the_secondary_gray_on_the_content_face() {
        let theme = Theme::default();
        let style = heading_text(&theme);
        assert_eq!(style.fg, Some(theme.colors.list_secondary));
        assert_eq!(style.underline_color, Some(CONTENT_MARK));
        assert_eq!(item_text(&theme).fg, Some(theme.colors.list_primary));
    }

    #[test]
    fn a_hovered_button_takes_the_hover_fill() {
        let theme = Theme::default();
        assert_eq!(button_hover(&theme).bg, Some(theme.colors.surface_hover));
        assert_eq!(button_text(&theme).bg, None);
    }
}
