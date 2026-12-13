//! The phone link's rows in the Account area: whether the AURA phone app,
//! signed in to the same zID, sees and drives this app's channels. The
//! session keeps the choice across restarts and says what it is
//! (`UiCommand::SetPhoneLink`); this side only asks for a change.

use super::super::shell::{on_off_row, PageRow, RowAction};
use super::super::App;
use crate::components::Value;
use crate::events::UiEvent;

/// What the row is called, as the phone app's empty state names it.
pub(super) const SHARE_LABEL: &str = "Share with my phone";

impl App {
    /// The phone link's heading, switch and what it does; none until the
    /// session said whether it has a phone link.
    pub(super) fn phone_link_rows(&self) -> Vec<PageRow> {
        let Some(on) = self.account.phone_link else {
            return Vec::new();
        };
        let what = if on {
            "The AURA phone app, signed in to this zID, sees and drives your channels"
        } else {
            "Turn on to see and drive your channels from the AURA phone app"
        };
        let mut rows = vec![
            PageRow::heading("Phone link"),
            on_off_row(SHARE_LABEL, on, RowAction::PhoneLink),
            PageRow::info("", what).tone(Value::Quiet),
        ];
        if on && self.account.user.is_none() {
            rows.push(PageRow::info("", "Sign in to zID to share").tone(Value::Quiet));
        }
        rows
    }

    /// Ask the session to turn the phone link the other way.
    pub(super) fn flip_phone_link(&mut self) {
        let Some(on) = self.account.phone_link else {
            return;
        };
        self.send_command_event(UiEvent::SetPhoneLink(!on));
    }
}
