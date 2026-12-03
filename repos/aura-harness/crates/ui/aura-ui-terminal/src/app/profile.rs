//! The Profile app: who is signed in, and what the UI already knows about
//! their account and their work. It is kept modest: everything here comes
//! from state the UI holds (`Account` and the lists), nothing is fetched
//! for it.
//!
//! - **Overview:** the display name or Guest, whether they are signed in
//!   to zOS, the zID, user id and sign-in date of their session, and Sign
//!   in, Sign out and Account details (what `/whoami` prints).
//! - **Plans:** the linked subscription plans, and the model, its route
//!   and the thinking level turns use.
//! - **Activity:** how many projects, agents, channels, permanent agents
//!   and archived agents there are, the plan of the agent on screen and
//!   its progress, and whether the API and the database sync are up.

use super::shell::{PageRow, RowAction, ShellApp};
use super::App;
use crate::components::Value;

/// The areas of Profile, in the left panel's order.
pub(crate) const AREAS: &[&str] = &["Overview", "Plans", "Activity"];

impl App {
    /// The rows of Profile's area `area`.
    pub(crate) fn profile_rows(&self, area: usize) -> Vec<PageRow> {
        match area {
            0 => self.profile_overview(),
            1 => self.profile_plans(),
            _ => self.profile_activity(),
        }
    }

    fn profile_overview(&self) -> Vec<PageRow> {
        let user = self.account.user.as_deref();
        let mut rows = vec![
            PageRow::heading("Account"),
            PageRow::info("Name", user.unwrap_or("Guest")),
            PageRow::info(
                "zOS",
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

    /// The signed-in account's zID, user id and sign-in date, each `not
    /// available` when the sign-in has no session to read them from (a
    /// router token from the environment). None for a guest.
    pub(crate) fn identity_rows(&self) -> Vec<PageRow> {
        if self.account.user.is_none() {
            return Vec::new();
        }
        let Some(zos) = &self.account.zos else {
            return ["zID", "User id", "Signed in"]
                .into_iter()
                .map(|label| PageRow::info(label, NOT_AVAILABLE).tone(Value::Quiet))
                .collect();
        };
        vec![
            PageRow::info("zID", zos.zid.as_str()),
            PageRow::info("User id", zos.user_id.as_str()),
            PageRow::info("Signed in", sign_in_date(zos.signed_in_at_ms)),
        ]
    }

    fn profile_plans(&self) -> Vec<PageRow> {
        let mut rows = vec![PageRow::heading("Linked plans")];
        if self.account.plans.is_empty() {
            rows.push(PageRow::info("None", "link one with /login claude").tone(Value::Quiet));
        }
        rows.extend(
            self.account
                .plans
                .iter()
                .map(|plan| PageRow::info(plan, "linked")),
        );
        rows.push(PageRow::heading("Model"));
        let model = self
            .current_model_option()
            .map_or(self.account.current_model.as_str(), |m| m.label.as_str());
        rows.push(PageRow::info("Model", or_none(model)));
        if let Some(route) = &self.account.model_route {
            rows.push(PageRow::info("Route", route.as_str()).tone(Value::Quiet));
        }
        let thinking = self.account.thinking.as_deref().unwrap_or("auto");
        rows.push(PageRow::info("Thinking", thinking));
        rows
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
        let api = if self.account.api_active {
            "active"
        } else {
            "off"
        };
        rows.push(PageRow::info("API", api));
        if let Some(sync) = &self.account.db_sync {
            rows.push(PageRow::info("Database sync", sync.as_str()).tone(Value::Error));
        }
        rows
    }

    /// Sign in, sign out or show the account's details. Signing in and
    /// the details need the chat, so Home comes to the front for them.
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
            _ => {}
        }
    }
}

/// What an identity row says when the sign-in does not carry the value.
const NOT_AVAILABLE: &str = "not available";

/// `ms` (Unix milliseconds) as `/whoami` writes the sign-in date:
/// `2025-06-15 15:06 UTC`.
fn sign_in_date(ms: i64) -> String {
    chrono::DateTime::from_timestamp_millis(ms).map_or_else(
        || NOT_AVAILABLE.to_string(),
        |at| at.format("%Y-%m-%d %H:%M UTC").to_string(),
    )
}

/// `value`, or `none` when it is empty.
fn or_none(value: &str) -> &str {
    if value.is_empty() {
        "none"
    } else {
        value
    }
}
