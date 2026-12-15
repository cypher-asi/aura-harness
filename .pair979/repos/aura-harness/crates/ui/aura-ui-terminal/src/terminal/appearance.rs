//! Day or night and the panels' borders in the terminal: the theme
//! follows the user's choice as it changes, keeps it in its file, and a
//! light theme fills the cells the terminal would leave in its own,
//! likely dark, background.

use super::Terminal;
use crate::{App, Theme};
use aura_ui::{Appearance, AppearanceFile};
use aura_ui_widgets::themes::ThemeChoice;
use ratatui::buffer::Buffer;
use ratatui::style::Color;
use tracing::warn;

/// What the terminal's theme comes from, and where the choice is kept.
pub(super) struct Looks {
    choice: ThemeChoice,
    file: AppearanceFile,
}

impl Looks {
    /// Following `theme` as it was given, keeping nothing: a terminal made
    /// without an appearance file still switches with `/theme`.
    pub(super) fn of(theme: &Theme) -> Self {
        let shown = Appearance {
            mode: theme.mode,
            borders: theme.borders,
            tab_style: theme.tab_style,
            icon_font: false,
        };
        Self {
            choice: ThemeChoice::new(shown, Some(&theme.name)),
            file: AppearanceFile::open(None),
        }
    }
}

impl Terminal {
    /// Draw with `choice` and keep the user's changes to it in `file`.
    /// Show the same appearance in the app (`App::restore_appearance`).
    #[must_use]
    pub fn with_appearance(mut self, file: AppearanceFile, choice: ThemeChoice) -> Self {
        self.theme = choice.theme();
        self.looks = Looks { choice, file };
        self
    }

    /// Take the change the user made in `app`, if any, draw with it from
    /// now on and keep it for the next run.
    pub(super) fn follow_appearance(&mut self, app: &mut App) {
        let Some(appearance) = app.take_appearance_change() else {
            return;
        };
        self.looks.choice.change(appearance);
        self.theme = self.looks.choice.theme();
        if let Err(e) = self.looks.file.keep(appearance) {
            let path = self.looks.file.path().map(|p| p.display().to_string());
            warn!(error = %e, path = ?path, "could not save the appearance");
        }
    }
}

/// Give every cell `buffer` left to the terminal's own colors the
/// theme's background and text instead, for a theme that fills its
/// background (`Theme::fills_background`). Cells drawn in a color keep it.
pub(crate) fn fill_background(buffer: &mut Buffer, theme: &Theme) {
    for cell in &mut buffer.content {
        if cell.bg == Color::Reset {
            cell.bg = theme.colors.background;
        }
        if cell.fg == Color::Reset {
            cell.fg = theme.colors.foreground;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use ratatui::layout::Rect;
    use ratatui::style::Style;

    #[test]
    fn only_cells_in_the_terminals_colors_are_filled() {
        let theme = Theme::day();
        let mut buffer = Buffer::empty(Rect::new(0, 0, 3, 1));
        let accent = Style::default()
            .fg(theme.colors.success)
            .bg(theme.colors.surface);
        buffer.set_string(1, 0, "x", accent);
        buffer.set_string(2, 0, "y", Style::default().fg(theme.colors.error));
        fill_background(&mut buffer, &theme);

        let cells = &buffer.content;
        assert_eq!(cells[0].bg, theme.colors.background);
        assert_eq!(cells[0].fg, theme.colors.foreground);
        assert_eq!(cells[1].fg, theme.colors.success, "drawn colors stay");
        assert_eq!(cells[1].bg, theme.colors.surface);
        assert_eq!(cells[2].fg, theme.colors.error);
        assert_eq!(cells[2].bg, theme.colors.background);
    }

    #[test]
    fn a_given_theme_is_followed_as_its_mode() {
        let theme = Theme::cyber()
            .with_panel_borders(false)
            .with_tab_style(crate::TabStyle::Bottom);
        let looks = Looks::of(&theme);
        assert_eq!(looks.choice.theme().name, "cyber");
        assert!(!looks.choice.appearance().borders.main);
        assert_eq!(looks.choice.appearance().tab_style, crate::TabStyle::Bottom);
        assert_eq!(looks.choice.theme().tab_style, crate::TabStyle::Bottom);
        assert_eq!(looks.file.path(), None);
    }
}
