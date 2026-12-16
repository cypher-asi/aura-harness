//! What the user chose about how the app looks, as the UI holds it while
//! it runs: the API a settings screen or a command changes it through,
//! and the change a front end takes each frame to redraw with the new
//! theme and keep the choice ([`aura_ui::AppearanceFile`]).
//!
//! The App draws with whatever theme its front end passes to `render`; it
//! only holds the choice and says when it changed, so the terminal and
//! the desktop each turn it into their own colors.

use super::App;
use aura_ui::{Appearance, BorderPanel, PanelBorders, TabStyle, ThemeMode};

/// The appearance and whether it changed since a front end last took it.
#[derive(Debug, Default)]
pub(crate) struct AppearanceState {
    current: Appearance,
    /// Set by a change the user made, until the front end takes it
    changed: bool,
}

impl App {
    /// How the app looks: day or night, the panels' borders, the tabs'
    /// style and the icon font.
    #[must_use]
    pub const fn appearance(&self) -> Appearance {
        self.appearance.current
    }

    /// Change how the app looks, as the user asked. The front end takes
    /// the change on its next frame ([`Self::take_appearance_change`]),
    /// redraws with it and keeps it for the next run.
    pub fn set_appearance(&mut self, appearance: Appearance) {
        if appearance != self.appearance.current {
            self.appearance.current = appearance;
            self.appearance.changed = true;
            self.request_redraw();
        }
    }

    /// Change to day or night.
    pub fn set_theme_mode(&mut self, mode: ThemeMode) {
        self.set_appearance(Appearance {
            mode,
            ..self.appearance()
        });
    }

    /// Change from day to night or back; the mode it changed to.
    pub fn toggle_theme_mode(&mut self) -> ThemeMode {
        let mode = self.appearance().mode.toggled();
        self.set_theme_mode(mode);
        mode
    }

    /// Draw the panels' tabs whole, with only their bottom line, or with
    /// no lines.
    pub fn set_tab_style(&mut self, tab_style: TabStyle) {
        self.set_appearance(Appearance {
            tab_style,
            ..self.appearance()
        });
    }

    /// Turn every top-level panel's border lines on or off.
    pub fn set_panel_borders(&mut self, on: bool) {
        self.set_appearance(Appearance {
            borders: PanelBorders::all(on),
            ..self.appearance()
        });
    }

    /// Turn `panel`'s border lines on or off, leaving the others.
    pub fn set_panel_border(&mut self, panel: BorderPanel, on: bool) {
        let look = self.appearance();
        self.set_appearance(Appearance {
            borders: look.borders.with(panel, on),
            ..look
        });
    }

    /// Whether the terminal's font draws Carbon's icons: on, the UI
    /// writes their private-use characters instead of the plain glyphs
    /// ([`Self::host_icons`]).
    pub fn set_icon_font(&mut self, on: bool) {
        self.set_appearance(Appearance {
            icon_font: on,
            ..self.appearance()
        });
    }

    /// Show `appearance` without counting it as the user's change: what a
    /// front end read at startup, or a change made in another tab.
    pub fn restore_appearance(&mut self, appearance: Appearance) {
        if appearance != self.appearance.current {
            self.appearance.current = appearance;
            self.request_redraw();
        }
    }

    /// The appearance the user changed to since this was last called, for
    /// the front end to draw with and keep.
    pub fn take_appearance_change(&mut self) -> Option<Appearance> {
        std::mem::take(&mut self.appearance.changed).then_some(self.appearance.current)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_change_is_taken_once() {
        let mut app = App::new();
        assert_eq!(app.take_appearance_change(), None);
        assert_eq!(app.toggle_theme_mode(), ThemeMode::Day);
        let taken = app.take_appearance_change().expect("changed");
        assert_eq!(taken.mode, ThemeMode::Day);
        assert_eq!(app.take_appearance_change(), None);
    }

    #[test]
    fn setting_the_same_value_is_no_change() {
        let mut app = App::new();
        app.set_panel_borders(true);
        app.set_theme_mode(ThemeMode::Night);
        assert_eq!(app.take_appearance_change(), None);
    }

    #[test]
    fn restoring_is_shown_but_not_reported() {
        let mut app = App::new();
        let day = Appearance {
            mode: ThemeMode::Day,
            borders: PanelBorders::all(false),
            tab_style: TabStyle::Full,
            icon_font: false,
        };
        app.restore_appearance(day);
        assert_eq!(app.appearance(), day);
        assert_eq!(app.take_appearance_change(), None);
        app.set_panel_borders(true);
        assert_eq!(
            app.take_appearance_change(),
            Some(Appearance {
                mode: ThemeMode::Day,
                borders: PanelBorders::all(true),
                tab_style: TabStyle::Full,
                icon_font: false,
            })
        );
    }

    #[test]
    fn one_panels_border_changes_alone() {
        let mut app = App::new();
        app.set_panel_border(BorderPanel::Kernel, false);
        let taken = app.take_appearance_change().expect("changed");
        assert_eq!(
            taken.borders,
            PanelBorders::all(true).with(BorderPanel::Kernel, false)
        );
        app.set_panel_border(BorderPanel::Kernel, false);
        assert_eq!(app.take_appearance_change(), None, "no change twice");
    }
}
