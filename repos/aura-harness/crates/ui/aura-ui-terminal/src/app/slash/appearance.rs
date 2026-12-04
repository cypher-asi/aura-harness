//! Appearance commands: `/theme` for day or night, `/borders` for every
//! panel's border lines at once. Both keep the choice for the next run,
//! through the front end ([`App::take_appearance_change`]).

use crate::app::{App, NotificationType};
use aura_ui::ThemeMode;

impl App {
    /// Run `cmd` when it is an appearance command; whether it was one.
    pub(super) fn appearance_command(&mut self, cmd: &str, arg: &str) -> bool {
        match cmd {
            "theme" => self.theme_command(arg),
            "borders" | "border" => self.borders_command(arg),
            _ => return false,
        }
        true
    }

    /// `/theme [day|night|light|dark]`: switch between day and night, or
    /// set one.
    fn theme_command(&mut self, arg: &str) {
        let mode = if arg.is_empty() {
            self.toggle_theme_mode()
        } else if let Some(mode) = ThemeMode::from_name(arg) {
            self.set_theme_mode(mode);
            mode
        } else {
            self.warn_usage(format!(
                "Unknown theme: {arg}. Use /theme day or /theme night."
            ));
            return;
        };
        self.notify_appearance(format!("Theme: {}", mode.name()));
    }

    /// `/borders [on|off]`: turn every panel's border lines on or off, or
    /// set them: bare, off while they are all on, else all on.
    fn borders_command(&mut self, arg: &str) {
        let on = match arg.to_ascii_lowercase().as_str() {
            "" => !self.appearance().borders.all_on(),
            "on" | "show" | "yes" | "true" => true,
            "off" | "hide" | "no" | "false" => false,
            _ => {
                self.warn_usage(format!(
                    "Unknown setting: {arg}. Use /borders on or /borders off."
                ));
                return;
            }
        };
        self.set_panel_borders(on);
        let state = if on { "on" } else { "off" };
        self.notify_appearance(format!("Panel borders: {state}"));
    }

    fn notify_appearance(&mut self, text: String) {
        self.notifications
            .show(Some((text, NotificationType::Success)));
    }

    fn warn_usage(&mut self, text: String) {
        self.notifications
            .show(Some((text, NotificationType::Warning)));
    }
}
