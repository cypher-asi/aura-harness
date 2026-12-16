//! Keys of the chat prompt: editing, history, scrolling and sending.

use crate::app::line_edit::LineEdit;
use crate::app::{slash, App, AppState, NotificationType};
use crate::components::{Message, MessageRole};
use crate::{events::UiEvent, terminal::KeyResult};
use aura_ui::provenance::PromptOrigin;
use crossterm::event::{KeyCode, KeyEvent, KeyModifiers};

impl App {
    /// Handle a key for the input line and the chat, once no view or
    /// overlay took it.
    pub(in crate::app) fn handle_chat_key(&mut self, key: KeyEvent) -> KeyResult {
        if self.chat_scroll_edge_key(key) || self.input_edge_key(key) || self.shift_row_key(key) {
            return KeyResult::continue_running();
        }
        if let Some(edit) = self.edit_input(key) {
            if edit == LineEdit::Changed {
                self.input.reset_slash_menu();
            }
            return KeyResult::continue_running();
        }
        match key.code {
            KeyCode::Enter => {
                if !self.input.text.trim().is_empty() {
                    return self.submit_input();
                }
                // Enter on an empty (or blank) prompt sends the oldest
                // queued message now, cancelling the turn that is running.
                if self.chat_state == AppState::Processing && self.hud.queued() > 0 {
                    self.send_queued_now();
                }
            }
            // A recalled `/command` keeps the slash menu closed so Up/Down
            // stay on history. In a multi-line input they move between its
            // lines first, and recall history from the first or last one.
            KeyCode::Up => self.chat_up_key(),
            KeyCode::Down => self.chat_down_key(),
            KeyCode::PageUp => {
                self.scroll_up(self.chat_page_rows());
            }
            KeyCode::PageDown => {
                self.scroll_down(self.chat_page_rows());
            }
            _ => {}
        }
        KeyResult::continue_running()
    }

    /// Ctrl+Home and Ctrl+End scroll the chat to its top or bottom.
    /// Returns whether the key was used.
    fn chat_scroll_edge_key(&mut self, key: KeyEvent) -> bool {
        if !key.modifiers.contains(KeyModifiers::CONTROL) {
            return false;
        }
        match key.code {
            KeyCode::Home => self.scroll_chat_to_top(),
            KeyCode::End => self.scroll_chat_to_bottom(),
            _ => return false,
        }
        true
    }

    /// Ctrl+Up and Ctrl+Down put the cursor at the input's start or end,
    /// and the box follows it there. Returns whether the key was used.
    fn input_edge_key(&mut self, key: KeyEvent) -> bool {
        if !key.modifiers.contains(KeyModifiers::CONTROL) {
            return false;
        }
        self.input.cursor_pos = match key.code {
            KeyCode::Up => 0,
            KeyCode::Down => self.input.text.len(),
            _ => return false,
        };
        // Drop where the wheel left the box, even with the cursor already
        // at that end, so the box shows it.
        self.input.input_view = None;
        true
    }

    /// Shift+Up and Shift+Down select a row up or down, or to the
    /// input's start or end from its first or last row. Returns whether
    /// the key was used.
    fn shift_row_key(&mut self, key: KeyEvent) -> bool {
        let up = match key.code {
            KeyCode::Up => true,
            KeyCode::Down => false,
            _ => return false,
        };
        if key.modifiers != KeyModifiers::SHIFT {
            return false;
        }
        self.select_input_row(up);
        true
    }

    /// Up in the prompt: the line above, or the previous history entry.
    /// A typed draft of several rows is not history: Up on its first row
    /// only goes to its start, as Down on its last only goes to its end.
    fn chat_up_key(&mut self) {
        if self.move_cursor_line(true) {
            return;
        }
        if !self.history().is_browsing() && self.is_multi_row_input() {
            self.input.cursor_pos = 0;
            return;
        }
        if let Some(prev) = self.history().previous().map(str::to_string) {
            self.input.text = prev;
            self.input.cursor_pos = self.input.text.len();
            self.input.slash_dismissed = true;
        }
    }

    /// Whether the input takes more than one row: wrapped as the box drew
    /// it last frame, else by its typed lines.
    fn is_multi_row_input(&self) -> bool {
        match self.areas.input_wrap {
            Some(width) => crate::input_wrap::row_starts(&self.input.text, width).len() > 1,
            None => self.input.text.contains('\n'),
        }
    }

    /// Down in the prompt: the line below, or the next newer history
    /// entry (an empty prompt past the newest).
    fn chat_down_key(&mut self) {
        if self.move_cursor_line(false) {
            return;
        }
        // A typed draft is not history: Down on its last line only
        // goes to its end.
        if !self.history().is_browsing() {
            self.input.cursor_pos = self.input.text.len();
            return;
        }
        if let Some(newer) = self.history().next_newer().map(str::to_string) {
            self.input.text = newer;
            self.input.cursor_pos = self.input.text.len();
            self.input.slash_dismissed = true;
        } else {
            self.input.text.clear();
            self.input.cursor_pos = 0;
        }
    }

    /// Submit the current input.
    pub(in crate::app) fn submit_input(&mut self) -> KeyResult {
        // With no agent on screen there is nobody to send to; the draft
        // stays for when one is. Commands still run.
        if self.no_agent_on_screen() && !self.input.text.trim_start().starts_with('/') {
            self.notifications
                .show(Some((self.app_send_refusal(), NotificationType::Warning)));
            return KeyResult::continue_running();
        }
        let text = std::mem::take(&mut self.input.text);
        self.input.cursor_pos = 0;
        self.history().add(&text);
        self.scroll_chat_to_bottom();

        let busy = self.chat_state == AppState::Processing;
        let agent_id = self.active_agent_id.clone();
        if self.terminal_mode {
            return self.run_terminal_command(text, busy, agent_id);
        }
        let text = self.link_channel_picks(text);

        if let Some(message) = slash::strip_plan(&text) {
            // In a channel's chat the coordinator hands the request out
            // for a plan the user reviews; bare, it says how.
            if self.coordinated_channel().is_some() {
                if message.is_empty() {
                    self.plan_hint();
                } else {
                    self.request_channel_plan(message);
                }
                return KeyResult::continue_running();
            }
            // A `/plan` word anywhere sends the rest in plan mode, never
            // as a build request ("/plan implement auth" asks for a plan).
            // On its own it enters or leaves plan mode.
            if message.is_empty() {
                self.request_plan_toggle();
                return KeyResult::continue_running();
            }
            self.request_plan_mode();
            return self.send_user_message(message, busy, agent_id);
        }
        if self.typed_review_go(&text) {
            return KeyResult::continue_running();
        }
        if text.starts_with('/') {
            return self.handle_command(&text);
        }
        if !busy && self.wants_build(&text) {
            self.request_build("");
            return KeyResult::continue_running();
        }
        self.send_user_message(text, busy, agent_id)
    }

    /// Run `text` at the terminal prompt as a command of `agent_id`; while
    /// `busy` it stays in the prompt instead.
    fn run_terminal_command(&mut self, text: String, busy: bool, agent_id: String) -> KeyResult {
        let command = text.trim().to_string();
        if command.is_empty() {
            return KeyResult::continue_running();
        }
        if busy {
            self.input.text = text;
            self.input.cursor_pos = self.input.text.len();
            self.notifications.show(Some((
                "Wait for this agent's turn to finish before running a command".to_string(),
                NotificationType::Warning,
            )));
            return KeyResult::continue_running();
        }
        self.add_message(Message::shell_at(&command, &self.shell_prompt));
        self.chat_state = AppState::Processing;
        self.status = "Running...".to_string();
        let cols = self.command_columns();
        if let Some(tx) = &self.link.event_tx {
            let _ = tx.try_send(UiEvent::RunCommand {
                agent_id,
                command,
                cols,
            });
        }
        KeyResult::continue_running()
    }

    /// Send `text` to the agent on screen as the input's Enter would,
    /// without its commands: the Notes sidekick's line.
    pub(crate) fn send_to_agent_on_screen(&mut self, text: String) {
        let busy = self.chat_state == AppState::Processing;
        let agent_id = self.active_agent_id.clone();
        let _ = self.send_user_message(text, busy, agent_id);
    }

    /// Show `text` in the chat (or queue it while `busy`) and send it to
    /// `agent_id`, with any attached images it names, after the quote of
    /// the reply being written in its chat (`app/reply`).
    fn send_user_message(&mut self, text: String, busy: bool, agent_id: String) -> KeyResult {
        let (images, previews) = self.take_images(&text);
        // The message comes to the top of the chat once it shows, with
        // the reply below it.
        self.pin_sent_message();
        let routed = self.routed_members(&text);
        let text = self.with_reply(&agent_id, text);

        // A message to channel members, not the coordinator: the app posts
        // it to the channel, which shows it here, and the members answer.
        // Nothing waits for the coordinator, busy or not.
        if let Some(codes) = routed {
            self.notifications.show(Some((
                format!("Sent to {}", codes.join(", ")),
                NotificationType::Success,
            )));
            if let Some(tx) = &self.link.event_tx {
                let _ = tx.try_send(UiEvent::UserMessage {
                    agent_id,
                    text,
                    shown: true,
                    attachments: images,
                });
            }
            return KeyResult::continue_running();
        }

        self.show_or_queue_sent(&text, busy, &images, previews);

        if let Some(tx) = &self.link.event_tx {
            let _ = tx.try_send(UiEvent::UserMessage {
                agent_id: agent_id.clone(),
                text,
                shown: !busy,
                attachments: images,
            });
        }
        if busy {
            self.pending.just_queued = Some(agent_id);
        }
        KeyResult::continue_running()
    }

    /// Show the message `text` just sent with `images` in the chat, or
    /// keep it, and what it carries, until a `busy` agent's turn shows it.
    fn show_or_queue_sent(
        &mut self,
        text: &str,
        busy: bool,
        images: &[crate::events::Attachment],
        previews: Vec<std::sync::Arc<crate::app::image_preview::ImagePreview>>,
    ) {
        // A busy agent reads the message before its next step, or once its
        // current work ends; the chat shows it at that point, so it lands
        // in order with the reply still streaming.
        let views = crate::app::images::sent_views(images);
        if busy && !images.is_empty() {
            self.queue_attachments(crate::app::images::QueuedAttachments {
                text: text.to_string(),
                previews,
                views,
            });
            self.notifications.show(Some((
                "Queued: the agent gets the images when its current work ends".to_string(),
                NotificationType::Success,
            )));
        } else if busy {
            self.notifications.show(Some((
                "Queued: sent when the current work ends. Enter on an empty prompt sends it now"
                    .to_string(),
                NotificationType::Success,
            )));
        } else {
            let files = crate::app::images::file_captions(&views);
            let message = Message::new(MessageRole::User, text)
                .with_origin(Some(PromptOrigin::User))
                .with_images(previews);
            self.add_message(message.with_files(files).with_attachments(views));
            self.chat_state = AppState::Processing;
            self.status = "Thinking...".to_string();
        }
    }
}
