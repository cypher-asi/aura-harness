//! Profile › Plans, and the plans in Settings › Account: each linked plan
//! with its details, and the rows that link another.
//!
//! ```text
//! CLAUDE MAX 20X                 one heading per linked plan
//!   Email      ada@x.com
//!   Token      ••••abcd          only the last four characters, ever
//!   Linked     2025-06-15 15:06 UTC
//!   Status     active            or: sign in again: <reason>
//!   Remove credential
//!
//! LINK A PLAN
//!   Claude      add another account
//!   ChatGPT     sign in
//!   OpenRouter  add a key
//! ```
//!
//! Everything comes from the plans the session sent
//! (`UiCommand::SetModels::linked`), which hold no token. A detail a plan
//! lacks (one linked before it was kept) reads `unknown`: nothing is made
//! up. Linking runs what `/login <provider>` does, so a plan linked here
//! shows on the page as soon as the session sends the plans again.

use super::super::shell::{PageRow, RowAction};
use super::super::App;
use super::sign_in_date;
use crate::components::Value;
use crate::events::{masked_token, LinkedPlanStatus, LinkedPlanView};

/// What a detail row says when the plan does not carry the value.
const UNKNOWN: &str = "unknown";

/// The plans that can be linked: the `/login` id, the name, and what
/// linking does once one is linked.
const LINKABLE: [(&str, &str, &str); 4] = [
    ("claude", "Claude", "add another account"),
    ("chatgpt", "ChatGPT", "add another account"),
    ("grok", "Grok", "add another account"),
    ("openrouter", "OpenRouter", "replace the key"),
];

/// The `/login` id of `provider_id` as the link rows take it, when it is
/// a plan that can be linked here.
fn linkable(provider_id: &str) -> Option<&'static str> {
    LINKABLE
        .iter()
        .find(|(id, _, _)| *id == provider_id)
        .map(|(id, _, _)| *id)
}

/// A detail row: `value`, or `unknown` in the quiet tone without one.
fn detail(label: &str, value: Option<String>) -> PageRow {
    match value {
        Some(value) => PageRow::info(label, value),
        None => PageRow::info(label, UNKNOWN).tone(Value::Quiet),
    }
}

/// The row saying whether `plan` can serve requests. One that needs a
/// new sign-in is a control that starts it.
fn status_row(plan: &LinkedPlanView) -> PageRow {
    match &plan.status {
        LinkedPlanStatus::Active => PageRow::info("Status", "active").tone(Value::Flag),
        LinkedPlanStatus::PlanDisabled => {
            PageRow::info("Status", "plan usage not enabled for this app").tone(Value::Error)
        }
        LinkedPlanStatus::NeedsSignIn { reason } => {
            let value = format!("sign in again: {reason}");
            match linkable(&plan.provider_id) {
                Some(id) => PageRow::control("Status", value, RowAction::LinkPlan(id)),
                None => PageRow::info("Status", value),
            }
            .tone(Value::Error)
        }
    }
}

/// `plan`'s heading and details. `heading` names it; the caller adds the
/// email when two plans would read the same.
fn plan_rows(plan: &LinkedPlanView, heading: &str) -> Vec<PageRow> {
    vec![
        PageRow::heading(heading),
        detail("Email", plan.email.clone()),
        detail("Token", plan.token_tail.as_deref().map(masked_token)),
        PageRow::info("Linked", sign_in_date(plan.linked_at_ms)),
        status_row(plan),
    ]
}

/// What heads `plan`, the one at `at` in `plans`: its name, with its
/// email after it when another plan has the same name.
fn heading_of(plans: &[LinkedPlanView], plan: &LinkedPlanView, at: usize) -> String {
    let name = plan.name();
    let shared = plans
        .iter()
        .enumerate()
        .any(|(other, p)| other != at && p.name() == name);
    match (&plan.email, shared) {
        (Some(email), true) => format!("{name} · {email}"),
        _ => name,
    }
}

impl App {
    /// A heading and the details of each linked plan, in link order; one
    /// quiet row when there are none.
    pub(crate) fn linked_plan_rows(&self) -> Vec<PageRow> {
        let plans = &self.account.linked;
        if plans.is_empty() {
            return vec![
                PageRow::heading("Linked plans"),
                PageRow::info("None", "link one below").tone(Value::Quiet),
            ];
        }
        plans
            .iter()
            .enumerate()
            .flat_map(|(at, plan)| {
                let mut rows = plan_rows(plan, &heading_of(plans, plan, at));
                if Self::tracks_usage(plan) {
                    rows.extend(self.usage_rows(plan, at));
                }
                if !plan.id.is_empty() && linkable(&plan.provider_id).is_some() {
                    if self.account.pending_unlink.as_ref() == Some(&plan.id) {
                        // A second click in the same place cancels, never deletes.
                        rows.push(PageRow::control(
                            "Cancel",
                            "keep credential",
                            RowAction::RemovePlan(at),
                        ));
                        rows.push(
                            PageRow::control(
                                "Confirm removal",
                                plan.email.as_deref().unwrap_or(&plan.provider),
                                RowAction::ConfirmRemovePlan(at),
                            )
                            .tone(Value::Error),
                        );
                    } else {
                        rows.push(PageRow::control(
                            "Remove credential",
                            "unlink on this device",
                            RowAction::RemovePlan(at),
                        ));
                    }
                }
                rows.push(PageRow::gap());
                rows
            })
            .collect()
    }

    /// A row per plan that can be linked, each running `/login <id>`.
    pub(crate) fn link_plan_rows(&self) -> Vec<PageRow> {
        let mut rows = vec![PageRow::heading("Link a plan")];
        rows.extend(LINKABLE.iter().map(|&(id, name, again)| {
            let linked = self.account.linked.iter().any(|p| p.provider_id == id);
            let first = if id == "openrouter" {
                "add a key"
            } else {
                "sign in"
            };
            PageRow::control(
                name,
                if linked { again } else { first },
                RowAction::LinkPlan(id),
            )
        }));
        rows
    }

    /// Profile › Plans: the linked plans, linking another, and where the
    /// model defaults are.
    pub(super) fn profile_plans(&self) -> Vec<PageRow> {
        let mut rows = self.pending.grok.rows();
        if self.pending.grok.active() {
            return rows;
        }
        rows.extend(self.linked_plan_rows());
        rows.extend(self.link_plan_rows());
        rows.push(PageRow::gap());
        rows.push(PageRow::heading("Models"));
        rows.push(PageRow::control(
            "Model defaults",
            "in Settings › Models",
            RowAction::OpenModelSettings,
        ));
        rows
    }
}
