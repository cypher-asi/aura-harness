//! The Appearance area: day or night mode, and the main panel's border
//! lines.
//!
//! The values are kept here, behind [`App::appearance`] and
//! [`App::set_appearance`], for the theming engine to read and to save:
//! that engine owns how they look and whether they outlive the run. Once
//! it lands, these two calls are where it is wired in.

use super::super::shell::{on_off_row, PageRow, RowAction};
use super::super::App;

/// How the UI looks, as the user set it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct AppearanceSettings {
    /// Night mode (the dark theme); day mode when false
    pub night: bool,
    /// Whether the main panel draws its border lines
    pub panel_borders: bool,
}

impl Default for AppearanceSettings {
    /// Night, with border lines: how the UI has always looked.
    fn default() -> Self {
        Self {
            night: true,
            panel_borders: true,
        }
    }
}

impl App {
    /// How the UI looks, as the user set it in Settings.
    #[must_use]
    pub const fn appearance(&self) -> AppearanceSettings {
        self.settings.appearance
    }

    /// Set how the UI looks, as a theming engine that loaded the user's
    /// choice does at start.
    pub fn set_appearance(&mut self, appearance: AppearanceSettings) {
        self.settings.appearance = appearance;
        self.request_redraw();
    }

    pub(super) fn appearance_rows(&self) -> Vec<PageRow> {
        let look = self.settings.appearance;
        let mode = if look.night { "night" } else { "day" };
        vec![
            PageRow::heading("Theme"),
            PageRow::control("Mode", mode, RowAction::Night),
            PageRow::heading("Main panel"),
            on_off_row("Border lines", look.panel_borders, RowAction::PanelBorders),
        ]
    }

    /// Flip the appearance setting `action` stands for.
    pub(super) fn step_appearance(&mut self, action: RowAction) {
        let mut look = self.settings.appearance;
        match action {
            RowAction::Night => look.night = !look.night,
            RowAction::PanelBorders => look.panel_borders = !look.panel_borders,
            _ => return,
        }
        self.set_appearance(look);
    }
}
