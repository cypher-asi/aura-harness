//! Mode commands: plan mode, building plans, work modes and approval levels.

use crate::{
    app::{App, NotificationType},
    components::{Message, MessageRole},
    events::UiEvent,
    mode_command::{parse_approval_command, ApprovalLevel, PermissionMode, SlashModeCommand},
};

/// What a bare `/plan` in a channel's chat says.
pub(in crate::app) const PLAN_HINT: &str =
    "Type what to plan: its plan comes back here for your review before anything is built";

impl App {
    /// Run `cmd` when it is a mode command; whether it was one.
    pub(super) fn mode_command(&mut self, cmd: &str, arg: &str) -> bool {
        match cmd {
            "plan" => self.request_plan_toggle(),
            "build" => self.request_build(arg),
            "mode" => self.handle_mode_command(arg),
            "approval" | "approvals" => self.handle_approval_command(arg),
            _ => return false,
        }
        true
    }

    /// Whether a turn owns the session, so the mode can't change under it.
    fn turn_running(&self) -> bool {
        self.is_busy()
    }

    /// `/plan`: enter plan mode, or leave it when the agent is already there.
    /// The event loop knows the mode from before plan mode, so the same
    /// command restores it. In a channel's chat it starts a planner
    /// ([`Self::request_channel_plan`]).
    pub(in crate::app) fn request_plan_toggle(&mut self) {
        if self.coordinated_channel().is_some() {
            self.plan_hint();
            return;
        }
        if let Some(tx) = &self.link.event_tx {
            let _ = tx.try_send(UiEvent::TogglePlan(self.active_agent_id.clone()));
        }
    }

    /// A bare `/plan` in a channel's chat: put `/plan ` in the input and
    /// say what it does, which is easy to miss.
    pub(in crate::app) fn plan_hint(&mut self) {
        self.input.text = "/plan ".to_string();
        self.input.cursor_pos = self.input.text.len();
        self.input.slash_dismissed = true;
        self.notifications
            .show(Some((PLAN_HINT.to_string(), NotificationType::Success)));
    }

    /// `/plan <message>`: put the active agent in plan mode, staying there
    /// when it already is, so the message that follows is sent under it.
    /// The event loop handles events in order, so the switch is recorded
    /// before the message starts a turn.
    pub(in crate::app) fn request_plan_mode(&mut self) {
        if let Some(tx) = &self.link.event_tx {
            let _ = tx.try_send(UiEvent::SetMode {
                agent_id: self.active_agent_id.clone(),
                mode: PermissionMode::Plan,
            });
        }
    }

    /// `/plan [message]` in a channel's chat. A message goes to the
    /// coordinator as `/plan <message>`, which shows in this chat, with its
    /// images, once its turn starts: the plan comes back here for the
    /// user's review before anything is built. None starts a planner, a
    /// new member waiting in plan mode in its own chat, which the session
    /// puts on screen.
    pub(in crate::app) fn request_channel_plan(&mut self, message: String) {
        let (images, previews) = self.take_images(&message);
        let planner = message.trim().is_empty();
        let shown = if planner {
            message.clone()
        } else {
            crate::events::plan_request(&message)
        };
        self.queue_attachments(crate::app::images::QueuedAttachments {
            text: shown,
            previews,
            views: crate::app::images::sent_views(&images),
        });
        let notice = if planner {
            "Starting a planner for the channel"
        } else {
            "Sent to the coordinator: the plan comes back here for your review"
        };
        self.notifications
            .show(Some((notice.to_string(), NotificationType::Success)));
        self.try_send_event(UiEvent::PlanInChannel {
            agent_id: self.active_agent_id.clone(),
            text: message,
            attachments: images,
        });
    }

    /// Ask the event loop to switch the active agent to `mode`. The badge
    /// changes once the switch is recorded and [`UiCommand::SetMode`] comes
    /// back.
    pub(in crate::app) fn request_mode(&mut self, mode: PermissionMode) {
        if self.hud.mode == Some(mode) {
            self.notifications.show(Some((
                format!("Already in {mode} mode"),
                NotificationType::Warning,
            )));
            return;
        }
        if let Some(tx) = &self.link.event_tx {
            let _ = tx.try_send(UiEvent::SetMode {
                agent_id: self.active_agent_id.clone(),
                mode,
            });
        }
    }

    /// Handle `/build [path]`: run the given plan, or the latest one.
    pub(in crate::app) fn request_build(&mut self, arg: &str) {
        if self.turn_running() {
            self.notifications.show(Some((
                "Wait for the current turn to finish before building".to_string(),
                NotificationType::Warning,
            )));
            return;
        }
        let path = (!arg.is_empty()).then(|| arg.to_string());
        if path.is_none() && self.account.active_plan.is_none() {
            self.notifications.show(Some((
                "No plan to build yet. Switch to plan mode with /plan and ask for one.".to_string(),
                NotificationType::Warning,
            )));
            return;
        }
        if let Some(tx) = &self.link.event_tx {
            let _ = tx.try_send(UiEvent::BuildPlan {
                agent_id: self.active_agent_id.clone(),
                path,
            });
        }
    }

    /// Whether `text` asks a plan-mode agent with a plan to build it, the
    /// way `/build` does: a bare "implement", "build it", "go ahead"...
    /// Anything longer is feedback on the plan and goes to the agent.
    pub(in crate::app) fn wants_build(&self, text: &str) -> bool {
        if self.hud.mode != Some(PermissionMode::Plan) || self.account.active_plan.is_none() {
            return false;
        }
        super::is_go_phrase(text)
    }

    /// `/mode`: show the agent's work mode and the others; `/mode
    /// <name>`: switch to one for the agent's next tool calls.
    pub(in crate::app) fn handle_mode_command(&mut self, arg: &str) {
        if arg.is_empty() {
            let current = self.hud.mode.unwrap_or_default();
            let mut report = format!("Mode: {current} — {}", current.description());
            for mode in [
                PermissionMode::Agent,
                PermissionMode::Plan,
                PermissionMode::ReadOnly,
                PermissionMode::Debug,
            ] {
                report.push_str(&format!("\n  {:<14}{}", mode.name(), mode.description()));
            }
            report.push_str("\n/plan enters plan mode, or leaves it.");
            report.push_str("\n/approval picks how much asks first.");
            self.add_message(Message::new(MessageRole::System, &report));
            return;
        }
        match SlashModeCommand::parse(arg) {
            Ok(command) => self.request_mode(command.requested),
            Err(e) => {
                self.notifications
                    .show(Some((e.to_string(), NotificationType::Warning)));
            }
        }
    }

    /// `/approval`: show the agent's approval level and the others;
    /// `/approval <level>`: switch to one for the agent's next tool calls.
    fn handle_approval_command(&mut self, arg: &str) {
        if arg.is_empty() {
            let current = self.hud.approval.unwrap_or_default();
            let mut report = format!("Approval: {current} — {}", current.description());
            for level in [
                ApprovalLevel::Yolo,
                ApprovalLevel::Xyolo,
                ApprovalLevel::Ask,
                ApprovalLevel::Strict,
            ] {
                report.push_str(&format!("\n  {:<14}{}", level.name(), level.description()));
            }
            report.push_str("\nShift+Tab cycles ask → strict → yolo.");
            self.add_message(Message::new(MessageRole::System, &report));
            return;
        }
        match parse_approval_command(arg) {
            Ok(level) => self.request_approval(level),
            Err(e) => {
                self.notifications
                    .show(Some((e.to_string(), NotificationType::Warning)));
            }
        }
    }

    /// Ask the event loop to switch the active agent to `level`. The badge
    /// changes once the switch is recorded and [`UiCommand::SetApproval`]
    /// comes back.
    pub(in crate::app) fn request_approval(&mut self, level: ApprovalLevel) {
        if self.hud.approval == Some(level) {
            self.notifications.show(Some((
                format!("Already at approval level {level}"),
                NotificationType::Warning,
            )));
            return;
        }
        if let Some(tx) = &self.link.event_tx {
            let _ = tx.try_send(UiEvent::SetApproval {
                agent_id: self.active_agent_id.clone(),
                level,
            });
        }
    }
}
