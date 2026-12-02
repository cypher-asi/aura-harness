//! The Appearance area: day or night mode, and the main panels' border
//! lines. Both go through the theming engine's API ([`App::appearance`],
//! [`App::toggle_theme_mode`], [`App::set_panel_borders`]): the front end
//! takes the change, redraws with the new theme and keeps it for the next
//! run.

use super::super::shell::{on_off_row, PageRow, RowAction};
use super::super::App;
use aura_ui::ThemeMode;

impl App {
    pub(super) fn appearance_rows(&self) -> Vec<PageRow> {
        let look = self.appearance();
        let mode = match look.mode {
            ThemeMode::Night => "night",
            ThemeMode::Day => "day",
        };
        vec![
            PageRow::heading("Theme"),
            PageRow::control("Mode", mode, RowAction::Night),
            PageRow::heading("Main panels"),
            on_off_row("Border lines", look.panel_borders, RowAction::PanelBorders),
        ]
    }

    /// Flip the appearance setting `action` stands for.
    pub(super) fn step_appearance(&mut self, action: RowAction) {
        match action {
            RowAction::Night => {
                self.toggle_theme_mode();
            }
            RowAction::PanelBorders => {
                let on = self.appearance().panel_borders;
                self.set_panel_borders(!on);
            }
            _ => {}
        }
    }
}
