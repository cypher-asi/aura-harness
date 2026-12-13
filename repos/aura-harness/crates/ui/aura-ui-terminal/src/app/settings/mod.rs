//! The Settings app: every setting the UI can change, gathered into
//! areas. The left panel lists the areas; the main panel shows the rows
//! of the one picked.
//!
//! | Area          | What is in it |
//! |---------------|---------------|
//! | Appearance    | Day or night mode, the main panel's border lines, the icon font |
//! | Models        | The model defaults: the model, Gate's route, the thinking level, the plan fallback |
//! | Permissions   | The work mode and approval level of the agent on screen, its policies |
//! | Notifications | The bell, desktop notifications, how long a turn runs before it alerts |
//! | Account       | Who is signed in, signing in and out, sharing with the phone app, each linked plan's details, linking another |
//! | Keyboard      | The shortcuts and commands, as the help shows them |
//!
//! Every row works through what the matching command does (`/model`,
//! `/thinking`, `/mode`, Shift+Tab, `/login`), so a setting changed here
//! is the same as one typed. The notification settings last for the
//! session; their defaults still come from the `AURA_TUI_*` variables.
//! Appearance goes through the theming engine, which saves it; the phone
//! link through the session, which saves it.

mod appearance;
mod areas;
mod notifications;
mod phone;

#[cfg(test)]
mod tests;

use super::shell::{PageRow, RowAction, Step};
use super::App;

/// The areas of Settings, in the left panel's order.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SettingsArea {
    Appearance,
    Models,
    Permissions,
    Notifications,
    Account,
    Keyboard,
}

impl SettingsArea {
    /// Every area, in the left panel's order.
    pub const ALL: [Self; 6] = [
        Self::Appearance,
        Self::Models,
        Self::Permissions,
        Self::Notifications,
        Self::Account,
        Self::Keyboard,
    ];

    /// The areas' names, in [`Self::ALL`]'s order.
    pub const NAMES: &'static [&'static str] = &[
        "Appearance",
        "Models",
        "Permissions",
        "Notifications",
        "Account",
        "Keyboard",
    ];

    /// The area at `index` in [`Self::ALL`].
    #[must_use]
    pub fn at(index: usize) -> Option<Self> {
        Self::ALL.get(index).copied()
    }

    /// The area named `name`, in any case; a prefix will do (`/settings
    /// notif`).
    #[must_use]
    pub fn named(name: &str) -> Option<Self> {
        let name = name.trim().to_lowercase();
        if name.is_empty() {
            return None;
        }
        Self::ALL
            .into_iter()
            .zip(Self::NAMES)
            .find(|(_, area)| area.to_lowercase().starts_with(&name))
            .map(|(area, _)| area)
    }
}

/// What Settings holds itself: the plan fallback last picked here, which
/// the UI is not told.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub(crate) struct SettingsState {
    /// The plan fallback picked here this session, as `/model fallback`
    /// takes it; `None` until one is
    pub(crate) plan_fallback: Option<usize>,
}

impl App {
    /// The rows of Settings' area `area`.
    pub(crate) fn settings_rows(&self, area: usize) -> Vec<PageRow> {
        match SettingsArea::at(area).unwrap_or(SettingsArea::Appearance) {
            SettingsArea::Appearance => self.appearance_rows(),
            SettingsArea::Models => self.model_rows(),
            SettingsArea::Permissions => self.permission_rows(),
            SettingsArea::Notifications => self.notification_rows(),
            SettingsArea::Account => self.account_rows(),
            SettingsArea::Keyboard => areas::keyboard_rows(),
        }
    }

    /// Change the setting `action` stands for, a choice stepping `step`.
    pub(super) fn run_setting(&mut self, action: RowAction, step: Step) {
        match action {
            RowAction::Night
            | RowAction::TabStyle
            | RowAction::PanelBorder(_)
            | RowAction::IconFont => {
                self.step_appearance(action, step);
            }
            RowAction::Bell | RowAction::DesktopNotify | RowAction::NotifyAfter => {
                self.step_alerts(action, step);
            }
            RowAction::PhoneLink => self.flip_phone_link(),
            _ => self.step_agent_setting(action, step),
        }
    }

    /// Bring Settings to the front on `area`, or on the area it was left
    /// on when `area` is empty: what `/settings [area]` does.
    pub(in crate::app) fn open_settings(&mut self, area: &str) {
        self.switch_shell_app(super::ShellApp::Settings);
        if area.trim().is_empty() {
            return;
        }
        match SettingsArea::named(area) {
            Some(found) => {
                let index = SettingsArea::ALL
                    .iter()
                    .position(|&a| a == found)
                    .unwrap_or(0);
                self.pick_shell_area(index);
            }
            None => self.notifications.show(Some((
                format!(
                    "No settings area `{area}`: use {}",
                    SettingsArea::NAMES.join(", ").to_lowercase()
                ),
                super::NotificationType::Warning,
            ))),
        }
    }
}
