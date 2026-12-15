//! What the UIs want noticed: a desktop notification, and the window
//! asking for attention in place of the terminal bell.

use super::{Effect, Shell};

impl Shell {
    /// Ring for what the UIs want noticed: a desktop notification when
    /// those are on, and the window asks for attention in place of the
    /// terminal bell.
    pub(super) fn raise_alerts(&mut self) {
        // An agent is in one tab, so each tab rings for its own.
        let mut alerts = Vec::new();
        for tab in self.tabs.iter_mut() {
            alerts.extend(tab.tui.take_alerts());
        }
        if alerts.is_empty() {
            return;
        }
        let settings = self.tabs.settings().alerts;
        if settings.desktop {
            for alert in &alerts {
                aura_ui_terminal::alerts::desktop_notify(alert);
            }
        }
        if settings.bell {
            self.effects.push(Effect::Attention);
        }
    }
}
