//! The Models, Permissions, Account and Keyboard areas: each row works
//! through what the matching command does.

use super::super::help_text;
use super::super::shell::{PageRow, RowAction, ShellApp, Step};
use super::super::slash::THINKING_LEVELS;
use super::super::App;
use crate::components::Value;
use crate::events::UiEvent;
use crate::mode_command::{ApprovalLevel, PermissionMode};

/// What `/model fallback` takes, in the order the row steps through.
const PLAN_FALLBACKS: [&str; 3] = ["default", "zos", "off"];

/// The work modes, in the order the row steps through.
const MODES: [PermissionMode; 4] = [
    PermissionMode::Agent,
    PermissionMode::Plan,
    PermissionMode::ReadOnly,
    PermissionMode::Debug,
];

/// The index `step` from `at` in a list of `count`, the ends wrapping.
const fn stepped(at: usize, count: usize, step: Step) -> usize {
    match step {
        Step::Next => (at + 1) % count,
        Step::Back => (at + count - 1) % count,
    }
}

/// The rows of the Keyboard area: the help's keys and commands.
pub(super) fn keyboard_rows() -> Vec<PageRow> {
    let mut rows = Vec::new();
    for (title, entries) in help_text::SECTIONS {
        rows.push(PageRow::heading(title));
        rows.extend(
            entries
                .iter()
                .map(|(keys, what)| PageRow::info(keys, *what)),
        );
    }
    rows
}

impl App {
    pub(super) fn model_rows(&self) -> Vec<PageRow> {
        let model = self
            .current_model_option()
            .map_or(self.account.current_model.as_str(), |m| m.label.as_str());
        let thinking = self.account.thinking.as_deref().unwrap_or("auto");
        let fallback = self
            .settings
            .plan_fallback
            .and_then(|at| PLAN_FALLBACKS.get(at).copied())
            .unwrap_or("not changed here");
        let mut rows = vec![
            PageRow::heading("Model"),
            PageRow::control("Model", model, RowAction::Model),
        ];
        if let Some(route) = &self.account.model_route {
            rows.push(PageRow::info("Route", route.as_str()).tone(Value::Quiet));
        }
        rows.extend([
            PageRow::control("Thinking", thinking, RowAction::Thinking),
            PageRow::heading("When a plan's limit is reached"),
            PageRow::control("Plan fallback", fallback, RowAction::PlanFallback),
        ]);
        rows
    }

    pub(super) fn permission_rows(&self) -> Vec<PageRow> {
        let mode = self.hud.mode.unwrap_or_default();
        let approval = self.hud.approval.unwrap_or_default();
        vec![
            PageRow::heading("The agent on screen"),
            PageRow::control("Work mode", mode.name(), RowAction::Mode),
            PageRow::control("Approval level", approval.name(), RowAction::Approval).tone(
                Value::flag_if(matches!(
                    approval,
                    ApprovalLevel::Yolo | ApprovalLevel::Xyolo
                )),
            ),
            PageRow::info("", approval.description()).tone(Value::Quiet),
            PageRow::heading("Rules"),
            PageRow::control("Policies", "show on Home", RowAction::Policies),
        ]
    }

    pub(super) fn account_rows(&self) -> Vec<PageRow> {
        let user = self.account.user.as_deref();
        let mut rows = vec![
            PageRow::heading("ZID"),
            PageRow::info("Signed in as", user.unwrap_or("nobody: local models only")),
        ];
        rows.extend(self.identity_rows());
        rows.push(if user.is_some() {
            PageRow::control("Sign out", "", RowAction::SignOut)
        } else {
            PageRow::control("Sign in", "email and password", RowAction::SignIn)
        });
        rows.push(PageRow::control(
            "Account details",
            "linked plans and usage",
            RowAction::AccountDetails,
        ));
        rows.extend(self.phone_link_rows());
        rows.push(PageRow::gap());
        rows.extend(self.linked_plan_rows());
        rows.extend(self.link_plan_rows());
        rows
    }

    /// Change the model, thinking, fallback, mode or approval setting
    /// `action` stands for, or show the policies.
    pub(super) fn step_agent_setting(&mut self, action: RowAction, step: Step) {
        match action {
            RowAction::Model => self.open_model_selector(),
            RowAction::Thinking => self.step_thinking(step),
            RowAction::PlanFallback => self.step_plan_fallback(step),
            RowAction::Mode => {
                let mode = self.hud.mode.unwrap_or_default();
                let at = MODES.iter().position(|&m| m == mode).unwrap_or(0);
                let next = MODES[stepped(at, MODES.len(), step)];
                self.handle_mode_command(next.name());
            }
            RowAction::Approval => {
                let level = self.hud.approval.unwrap_or_default();
                let next = match step {
                    Step::Next => level.next(),
                    Step::Back => level.next().next(),
                };
                self.request_approval(next);
            }
            RowAction::Policies => {
                self.switch_shell_app(ShellApp::Home);
                self.show_policies();
            }
            _ => {}
        }
    }

    fn step_thinking(&mut self, step: Step) {
        let current = self.account.thinking.as_deref().unwrap_or("auto");
        let at = THINKING_LEVELS
            .iter()
            .position(|(level, _)| *level == current)
            .unwrap_or(0);
        let (next, _) = THINKING_LEVELS[stepped(at, THINKING_LEVELS.len(), step)];
        self.handle_thinking_command(next);
    }

    fn step_plan_fallback(&mut self, step: Step) {
        let at = self.settings.plan_fallback.unwrap_or(0);
        let next = if self.settings.plan_fallback.is_none() && step == Step::Next {
            0
        } else {
            stepped(at, PLAN_FALLBACKS.len(), step)
        };
        self.settings.plan_fallback = Some(next);
        let value = PLAN_FALLBACKS[next].to_string();
        self.send_command_event(UiEvent::SetPlanFallback(Some(value)));
    }
}
