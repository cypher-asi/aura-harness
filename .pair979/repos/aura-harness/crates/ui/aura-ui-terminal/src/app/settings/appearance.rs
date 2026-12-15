//! The Appearance area: day or night mode, how the panels' tabs are
//! drawn, each top-level panel's border lines, and in a terminal whether
//! its font draws Carbon's icons. All go through the theming engine's API
//! ([`App::appearance`], [`App::toggle_theme_mode`],
//! [`App::set_tab_style`], [`App::set_panel_border`],
//! [`App::set_icon_font`]): the front end takes the change, redraws with
//! the new theme and keeps it for the next run. A front end that draws the
//! icons itself (the desktop) has no icon font row.

use super::super::shell::{on_off_row, PageRow, RowAction, Step};
use super::super::App;
use aura_ui::{BorderPanel, ThemeMode};

impl App {
    pub(super) fn appearance_rows(&self) -> Vec<PageRow> {
        let look = self.appearance();
        let mode = match look.mode {
            ThemeMode::Night => "night",
            ThemeMode::Day => "day",
        };
        let mut rows = vec![
            PageRow::heading("Theme"),
            PageRow::control("Mode", mode, RowAction::Night),
            PageRow::control("Tab style", look.tab_style.label(), RowAction::TabStyle),
            PageRow::heading("Panel borders"),
        ];
        rows.extend(BorderPanel::ALL.map(|panel| {
            on_off_row(
                panel.label(),
                look.borders.of(panel),
                RowAction::PanelBorder(panel),
            )
        }));
        if !self.front_end_draws_icons() {
            rows.extend([
                PageRow::heading("Icons"),
                on_off_row("Carbon icon font", look.icon_font, RowAction::IconFont),
            ]);
        }
        rows
    }

    /// Flip the appearance setting `action` stands for, or step it
    /// `step` when it has more than two values.
    pub(super) fn step_appearance(&mut self, action: RowAction, step: Step) {
        match action {
            RowAction::Night => {
                self.toggle_theme_mode();
            }
            RowAction::TabStyle => {
                let style = self.appearance().tab_style;
                self.set_tab_style(match step {
                    Step::Next => style.next(),
                    Step::Back => style.previous(),
                });
            }
            RowAction::PanelBorder(panel) => {
                let on = self.appearance().borders.of(panel);
                self.set_panel_border(panel, !on);
            }
            RowAction::IconFont => {
                let on = self.appearance().icon_font;
                self.set_icon_font(!on);
            }
            _ => {}
        }
    }
}
