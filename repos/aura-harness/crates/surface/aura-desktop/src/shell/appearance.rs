//! Day or night and the panels' borders in the window: a change the
//! user makes in any tab (`/theme`, `/borders`, a settings screen)
//! repaints the whole window with the new theme, shows in every tab, and
//! is kept in the user's appearance file, read once when the window
//! opens (see [`aura_ui_terminal::AppearanceFile`]).

use super::{Options, Shell};
use crate::grid::Palette;
use aura_ui_terminal::themes::ThemeChoice;
use aura_ui_terminal::{Appearance, AppearanceFile, Theme};

/// What the window's theme comes from, and where the choice is kept.
pub(super) struct Looks {
    choice: ThemeChoice,
    /// Keeps nothing in the demo and in tests
    file: AppearanceFile,
}

impl Looks {
    /// The appearance kept at `options.appearance_file`, with the theme
    /// `options.theme` asked for this run.
    pub(super) fn open(options: &Options) -> Self {
        let file = AppearanceFile::open(options.appearance_file.clone());
        let choice = ThemeChoice::new(file.appearance(), options.theme.as_deref());
        Self { choice, file }
    }

    /// What the tabs show.
    pub(super) const fn appearance(&self) -> Appearance {
        self.choice.appearance()
    }

    /// The theme the tabs are drawn with.
    pub(super) fn theme(&self) -> Theme {
        self.choice.theme()
    }
}

impl Shell {
    /// Take the change the user made in any tab, if any: draw the window
    /// with it from now on, show it in every tab and keep it.
    pub(super) fn follow_appearance(&mut self) {
        let changes: Vec<Appearance> = self
            .tabs
            .iter_mut()
            .filter_map(|tab| tab.tui.take_appearance_change())
            .collect();
        // Only one tab is in front to change it; the last wins otherwise.
        let Some(&appearance) = changes.last() else {
            return;
        };
        self.looks.choice.change(appearance);
        self.tui_theme = self.looks.theme();
        self.palette = Palette::from_theme(&self.tui_theme);
        self.tabs.show_appearance(appearance);
        self.dirty = true;
        if let Err(e) = self.looks.file.keep(appearance) {
            let path = self.looks.file.path().map(|p| p.display().to_string());
            tracing::warn!(error = %e, path = ?path, "could not save the appearance");
        }
    }
}

#[cfg(test)]
mod tests {
    use crate::shell::tests::stage;
    use aura_ui_terminal::{Appearance, BorderPanel, PanelBorders, ThemeMode};

    #[test]
    fn a_change_in_one_tab_repaints_the_window_and_reaches_every_tab() {
        let mut h = stage();
        let night_bg = h.shell.palette.bg;
        h.shell.tabs.front_mut().tui.set_theme_mode(ThemeMode::Day);
        h.shell.follow_appearance();

        assert_eq!(h.shell.tui_theme.name, "day");
        assert_ne!(
            h.shell.palette.bg, night_bg,
            "the window's background follows"
        );
        assert!(h.shell.dirty());
        for tab in h.shell.tabs.iter() {
            assert_eq!(tab.tui.appearance().mode, ThemeMode::Day);
        }
        assert_eq!(h.shell.tabs.front_mut().tui.take_appearance_change(), None);
        let opened = crate::tab::Tab::new(9, h.shell.tabs.settings());
        assert_eq!(opened.tui.appearance().mode, ThemeMode::Day, "new tabs too");
    }

    #[test]
    fn borders_follow_too() {
        let mut h = stage();
        h.shell.tabs.front_mut().tui.set_panel_borders(false);
        h.shell.follow_appearance();
        assert!(!h.shell.tui_theme.panel_borders);
        assert_eq!(
            h.shell.looks.appearance(),
            Appearance {
                mode: ThemeMode::Night,
                borders: PanelBorders::all(false),
                tab_style: aura_ui_terminal::TabStyle::Full,
                icon_font: false,
            }
        );
    }

    #[test]
    fn a_tab_style_reaches_the_windows_palette_and_every_tab() {
        use aura_ui_terminal::TabStyle;

        let mut h = stage();
        h.shell
            .tabs
            .front_mut()
            .tui
            .set_tab_style(TabStyle::Borderless);
        h.shell.follow_appearance();
        assert_eq!(h.shell.tui_theme.tab_style, TabStyle::Borderless);
        assert_eq!(h.shell.palette.tab_style, TabStyle::Borderless);
        assert_eq!(h.shell.looks.appearance().tab_style, TabStyle::Borderless);
        assert!(h.shell.dirty());
        for tab in h.shell.tabs.iter() {
            assert_eq!(tab.tui.appearance().tab_style, TabStyle::Borderless);
        }
    }

    #[test]
    fn one_panels_border_reaches_the_window_and_every_tab() {
        let mut h = stage();
        h.shell
            .tabs
            .front_mut()
            .tui
            .set_panel_border(BorderPanel::Side, false);
        h.shell.follow_appearance();
        let borders = PanelBorders::all(true).with(BorderPanel::Side, false);
        assert_eq!(h.shell.tui_theme.borders, borders);
        for tab in h.shell.tabs.iter() {
            assert_eq!(tab.tui.appearance().borders, borders);
        }
    }

    #[test]
    fn the_title_bars_are_still_found_with_the_borders_off() {
        use crate::chrome::Divider;
        use aura_ui_terminal::{ChatTab, PaneTab};

        let mut h = stage();
        h.seed(false);
        let chat = PaneTab::Chat(ChatTab::Chat);
        h.shell.frame(h.now);
        let framed = h.shell.chrome.spot(chat);
        assert!(framed.is_some(), "a bar with borders");

        h.shell.tabs.front_mut().tui.set_panel_borders(false);
        h.shell.frame(h.now);
        assert_eq!(
            h.shell.chrome.spot(chat),
            framed,
            "the same bar, where it was"
        );
        assert!(h.shell.chrome.band(Divider::Agents).is_some());
    }
}
