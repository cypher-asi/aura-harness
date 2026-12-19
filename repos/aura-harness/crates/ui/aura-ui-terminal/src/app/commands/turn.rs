//! Turns starting and ending, notices, and the conversation as a whole.

use crate::app::{App, AppState, NotificationType, MAX_MESSAGES};
use crate::components::{Activity, BootConsole, Message, MessageRole};
use crate::events::{
    MessageData, ShownPrompt, UiCommand, UploadOutcome, ERROR_PREFIX, SUCCESS_PREFIX,
    WARNING_PREFIX,
};

impl App {
    /// Apply a command about the turn, a notice or the whole
    /// conversation; any other comes back.
    pub(super) fn turn_ui_command(&mut self, cmd: UiCommand) -> Option<UiCommand> {
        match cmd {
            UiCommand::SetStatus(status) => self.status = status,
            UiCommand::ShowError(msg) => {
                self.cmd_notification(&msg, ERROR_PREFIX, NotificationType::Error);
            }
            UiCommand::ShowSuccess(msg) => {
                self.cmd_notification(&msg, SUCCESS_PREFIX, NotificationType::Success);
            }
            UiCommand::ShowWarning(msg) => {
                self.cmd_notification(&msg, WARNING_PREFIX, NotificationType::Warning);
            }
            UiCommand::Complete => self.cmd_complete(),
            UiCommand::TurnStarted { prompt } => self.cmd_turn_started(prompt),
            UiCommand::ClearConversation => self.cmd_clear_conversation(),
            UiCommand::LoadConversation(history) => self.cmd_load_conversation(history),
            UiCommand::ChatReady => self.reveal_chat(),
            UiCommand::Uploads(UploadOutcome::Stored(stored)) => self.attachments_stored(&stored),
            UiCommand::Uploads(UploadOutcome::Failed {
                attachments,
                reason,
            }) => self.attachments_failed(&attachments, &reason),
            other => return Some(other),
        }
        None
    }

    /// End every activity block still in progress, e.g. when the turn ends.
    fn finish_live_activity(&mut self) {
        for message in &mut self.messages {
            if message.is_live_activity() {
                message.update_activity(|activity| activity.finish("interrupted"));
            }
        }
    }

    fn cmd_notification(&mut self, msg: &str, prefix: &str, kind: NotificationType) {
        self.add_message(Message::new(MessageRole::System, &format!("{prefix}{msg}")));
        self.notifications.show(Some((msg.to_string(), kind)));
    }

    fn cmd_complete(&mut self) {
        self.end_live_reply(false);
        self.finish_live_activity();
        self.show_early_policies();
        // A dialog stays open, and a sign-in prompt keeps the input.
        if matches!(
            self.chat_state,
            AppState::Processing | AppState::AwaitingApproval
        ) {
            self.chat_state = AppState::Idle;
        }
        self.status = "Ready".to_string();
        self.refresh_sandbox();
        if self.log.is_open() {
            self.request_log();
        }
    }

    fn cmd_turn_started(&mut self, prompt: Option<ShownPrompt>) {
        if let Some(ShownPrompt {
            text: prompt,
            origin,
        }) = prompt
        {
            let message = Message::new(MessageRole::User, &prompt).with_origin(Some(origin));
            let message = match self.take_queued(&prompt) {
                Some(queued) => message
                    .with_images(queued.previews)
                    .with_files(crate::app::images::file_captions(&queued.views))
                    .with_attachments(queued.views),
                None => message,
            };
            self.add_message(message);
        }
        // A turn the user did not start (a background completion notice)
        // must not hide a login prompt or an approval on screen.
        if self.chat_state == AppState::Idle {
            self.chat_state = AppState::Processing;
            self.status = "Thinking...".to_string();
        }
    }

    fn cmd_clear_conversation(&mut self) {
        self.messages.clear();
        self.chat.early_policies.clear();
    }

    /// Show `history`, the agent's chat as its record has it. A chat with
    /// a turn in flight keeps what the record does not have yet: its
    /// steps, the reply still streaming and the decisions waiting for
    /// their calls (`mid_turn_load`).
    fn cmd_load_conversation(&mut self, history: Vec<MessageData>) {
        let live = self.is_busy().then(|| self.take_live_steps());
        if live.is_none() {
            self.cmd_clear_conversation();
            self.chat.streaming_content.clear();
        }
        let expanded = self.chat.activity_expanded;
        self.messages.extend(
            history
                .into_iter()
                .map(|data| history_message(data, expanded)),
        );
        if let Some(live) = live {
            self.merge_live_steps(live);
        }
        while self.messages.len() > MAX_MESSAGES {
            self.messages.pop_front();
        }
        self.scroll_offset = 0;
        self.reveal_chat();
    }
}

/// The chat message of `data`, one message of a loaded history; activity
/// blocks start open when `expanded`.
fn history_message(data: MessageData, expanded: bool) -> Message {
    let mut msg = if let Some(boot) = &data.boot {
        Message::boot(BootConsole::replay(boot, data.timestamp_ms))
    } else if let Some(activity) = &data.activity {
        Message::activity(Activity::from(activity), expanded)
    } else if let Some(command) = data.command.as_deref() {
        // A command kept before folders were shows after the terminal's
        // prompt of the moment.
        let mut msg = match &data.command_dir {
            Some(dir) => Message::shell_at(command, &crate::app::shell_prompt::for_dir(dir)),
            None => Message::shell(command),
        };
        msg.finish_shell("", None);
        msg
    } else {
        Message::new(data.role, &data.content).with_origin(data.origin.clone())
    };
    if let Some(ts) = data
        .timestamp_ms
        .and_then(|ms| i64::try_from(ms).ok())
        .and_then(chrono::DateTime::from_timestamp_millis)
    {
        msg = msg.with_timestamp(ts);
    }
    if let Some(model) = &data.model {
        msg.set_model(model);
    }
    msg.set_usage(data.usage);
    if let Some(to) = data.moved {
        msg.set_moved(to);
    }
    crate::app::images::with_attachment_views(msg, &data.attachments)
}
