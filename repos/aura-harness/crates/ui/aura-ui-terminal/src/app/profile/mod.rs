//! The Profile app: who is signed in, and what the UI knows about their
//! account and their work. Overview, Plans and Activity come from state
//! the UI holds (`Account` and the lists); Billing is the one area read
//! from a service, zpay through the gateway (see [`billing`]).
//!
//! - **Overview:** the display name or Guest, whether they are signed in
//!   to ZID, the email, identity id and sign-in date of their session, and Sign
//!   in, Sign out and Account details (what `/whoami` prints).
//! - **Plans:** each linked subscription plan with its details (provider,
//!   tier, email, masked token, link date, status), rows that link
//!   another plan, and a row to the model defaults in Settings › Models
//!   (see [`plans`]).
//! - **Billing:** credits (balance and usage), the plan and its billing
//!   period, credit history and payments, drawn as the widgets' `Billing`
//!   zui component (see [`billing`]).
//! - **Activity:** how many projects, agents, channels, permanent agents
//!   and archived agents there are, the plan of the agent on screen and
//!   its progress, and whether the API and the database sync are up.

pub(crate) mod billing;
pub(crate) mod grok;
mod plans;

#[cfg(test)]
mod tests;

use super::shell::{PageRow, RowAction, ShellApp};
use super::App;
use crate::components::Value;

/// The areas of Profile, in the left panel's order.
pub(crate) const AREAS: &[&str] = &["Overview", "Plans", "Billing", "Activity"];

/// Billing's index in [`AREAS`]: its page is a zui component, not rows.
pub(crate) const BILLING_AREA: usize = 2;

impl App {
    /// The rows of Profile's area `area`.
    pub(crate) fn profile_rows(&self, area: usize) -> Vec<PageRow> {
        match area {
            0 => self.profile_overview(),
            1 => self.profile_plans(),
            BILLING_AREA => Vec::new(),
            _ => self.profile_activity(),
        }
    }

    fn profile_overview(&self) -> Vec<PageRow> {
        let user = self.account.user.as_deref();
        let mut rows = vec![
            PageRow::heading("Account"),
            PageRow::info("Name", user.unwrap_or("Guest")),
            PageRow::info(
                "ZID",
                if user.is_some() {
                    "signed in"
                } else {
                    "not signed in: local models only"
                },
            )
            .tone(Value::flag_if(user.is_some())),
        ];
        rows.extend(self.identity_rows());
        rows.push(PageRow::heading("Actions"));
        if user.is_some() {
            rows.push(PageRow::control("Sign out", "", RowAction::SignOut));
        } else {
            rows.push(PageRow::control(
                "Sign in",
                "email and password",
                RowAction::SignIn,
            ));
        }
        rows.push(PageRow::control(
            "Account details",
            "linked plans and usage",
            RowAction::AccountDetails,
        ));
        rows
    }

    /// The signed-in account's email, identity id and sign-in date, each
    /// `not available` when the sign-in has no session to read them from
    /// (a token from the environment). None for a guest.
    pub(crate) fn identity_rows(&self) -> Vec<PageRow> {
        if self.account.user.is_none() {
            return Vec::new();
        }
        let Some(zid) = &self.account.zid else {
            return ["Email", "Identity id", "Signed in"]
                .into_iter()
                .map(|label| PageRow::info(label, NOT_AVAILABLE).tone(Value::Quiet))
                .collect();
        };
        vec![
            PageRow::info("Email", zid.email.as_str()),
            PageRow::info("Identity id", zid.identity_id.as_str()),
            PageRow::info("Signed in", sign_in_date(zid.signed_in_at_ms)),
        ]
    }

    fn profile_activity(&self) -> Vec<PageRow> {
        let count = |n: usize| n.to_string();
        let mut rows = vec![
            PageRow::heading("Work"),
            PageRow::info("Projects", count(self.project_list.projects.len())),
            PageRow::info("Agents", count(self.agents.len())),
            PageRow::info("Channels", count(self.channels().len())),
            PageRow::info("Permanent agents", count(self.definitions.items.len())),
            PageRow::info("Archived agents", count(self.archived.items.len())),
        ];
        if let Some(plan) = &self.account.active_plan {
            let (closed, total) = plan.progress();
            rows.push(PageRow::info("Plan on screen", plan.name.as_str()));
            rows.push(PageRow::info(
                "Its progress",
                format!("{closed} of {total} done"),
            ));
        }
        rows.push(PageRow::heading("Connection"));
        let api = if self.api_active() { "active" } else { "off" };
        rows.push(PageRow::info("API", api));
        if let Some(sync) = &self.account.db_sync {
            rows.push(PageRow::info("Database sync", sync.as_str()).tone(Value::Error));
        }
        rows
    }

    /// Sign in, sign out, show the account's details, link a plan or open
    /// the model defaults. Signing in, linking and the details need the
    /// chat, so Home comes to the front for them.
    pub(super) fn run_account_action(&mut self, action: RowAction) {
        match action {
            RowAction::SignIn => {
                self.switch_shell_app(ShellApp::Home);
                self.start_login();
            }
            RowAction::SignOut => self.send_command_event(crate::events::UiEvent::Logout),
            RowAction::AccountDetails => {
                self.switch_shell_app(ShellApp::Home);
                self.send_command_event(crate::events::UiEvent::Whoami);
            }
            RowAction::LinkPlan(provider) => {
                if provider != "grok" {
                    self.switch_shell_app(ShellApp::Home);
                }
                self.start_link(provider, false);
            }
            RowAction::OpenModelSettings => self.open_settings("models"),
            _ => {}
        }
    }
}

/// What an identity row says when the sign-in does not carry the value.
const NOT_AVAILABLE: &str = "not available";

/// `ms` (Unix milliseconds) as `/whoami` writes the sign-in date:
/// `2025-06-15 15:06 UTC`.
pub(super) fn sign_in_date(ms: i64) -> String {
    chrono::DateTime::from_timestamp_millis(ms).map_or_else(
        || NOT_AVAILABLE.to_string(),
        |at| at.format("%Y-%m-%d %H:%M UTC").to_string(),
    )
}
