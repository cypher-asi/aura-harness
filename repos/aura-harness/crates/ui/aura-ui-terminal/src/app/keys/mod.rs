//! Key event handling for the App.

mod chat;
mod modal;
mod normal;
mod panels;

use super::agent_views::input_is_prompt_answer;
use super::{App, AppState, Dialog, ModalKind, NotificationType, PanelFocus};
use crate::{events::UiEvent, input::InputHistory, terminal::KeyResult};
use crossterm::event::{KeyCode, KeyEvent, KeyModifiers};

/// Ctrl+V, or Cmd+V (Super) for terminals that report it: paste into the
/// input, the chat's draft or a prompt's answer.
fn is_paste_key(key: KeyEvent) -> bool {
    key.modifiers
        .intersects(KeyModifiers::CONTROL | KeyModifiers::SUPER)
        && key.code == KeyCode::Char('v')
}

impl App {
    /// Handle a key event.
    pub fn handle_key(&mut self, key: KeyEvent) -> KeyResult {
        // Esc during a drag puts the list back and is used up.
        if key.code == KeyCode::Esc && self.cancel_reorder() {
            return KeyResult::continue_running();
        }
        self.notifications.current = None;
        self.clear_selection();
        // A key brings each list scrolled by the wheel back to its
        // highlight.
        self.follow_highlights();
        self.keep_channel_focus_on_screen();
        let just_queued = self.pending.just_queued.take();

        // Enter right after queueing a message sends it now: the event
        // loop gets the message first, so its queue holds it even when the
        // `SetQueue` showing it has not arrived yet.
        if just_queued.as_deref() == Some(self.active_agent_id.as_str())
            && key.code == KeyCode::Enter
            && key.modifiers.is_empty()
            && self.input.text.is_empty()
            && self.state() == AppState::Processing
            && self.context_menu.is_none()
            && self.detail.view.is_none()
        {
            self.send_queued_now();
            return KeyResult::continue_running();
        }

        if let Some(modal) = self.modal() {
            self.modal_key(modal, key);
            return KeyResult::continue_running();
        }
        if self.context_menu.is_some() && self.handle_context_menu_key(key) {
            return KeyResult::continue_running();
        }
        if self.workflow_key(key) {
            return KeyResult::continue_running();
        }
        if key.modifiers.contains(KeyModifiers::CONTROL)
            && key.code == KeyCode::Char('x')
            && matches!(self.state(), AppState::Idle | AppState::Processing)
        {
            self.toggle_chat_expanded();
            return KeyResult::continue_running();
        }
        if self.detail.view.is_some() {
            self.handle_detail_key(key);
            return KeyResult::continue_running();
        }

        let result = self.dispatch_key(key);
        self.sync_mentions();
        result
    }

    /// A key for the modal on top, which takes every key while it is open.
    fn modal_key(&mut self, modal: ModalKind, key: KeyEvent) {
        match modal {
            ModalKind::Approval => self.handle_approval_key(key),
            ModalKind::Dialog(Dialog::Help) => self.help_key(key),
            ModalKind::Dialog(Dialog::ProjectInfo | Dialog::Context) => self.close_dialog(),
            ModalKind::Dialog(Dialog::ModelSelector) => self.handle_model_selector_key(key),
            ModalKind::Dialog(Dialog::FolderPicker) => self.handle_folder_picker_key(key),
            ModalKind::Dialog(Dialog::ChannelForm) => self.handle_channel_form_key(key),
        }
        self.sync_mentions();
    }

    fn dispatch_key(&mut self, key: KeyEvent) -> KeyResult {
        if input_is_prompt_answer(self.chat_state) && is_paste_key(key) {
            self.request_paste();
            return KeyResult::continue_running();
        }
        match self.chat_state {
            AppState::LoginEmail | AppState::LoginPassword | AppState::LinkCode => {
                self.handle_login_key(key)
            }
            AppState::IntegrationInput => self.handle_integration_input_key(key),
            AppState::WorkflowInput => self.handle_workflow_input_key(key),
            _ => self.handle_normal_key(key),
        }
    }

    /// Handle key while a record or file covers the chat panel. A file
    /// takes vim keys; on a record, Esc, `q` or Enter closes it and the
    /// rest scroll it.
    fn handle_detail_key(&mut self, key: KeyEvent) {
        let screen = self.detail_screen();
        if let Some((file, scroll)) = self.file_view_mut() {
            if file.handle_key(key, scroll, screen) == super::vim::Outcome::Close
                && !self.return_to_graph()
            {
                self.close_detail();
            }
            return;
        }
        if self.detail.view == Some(super::DetailView::Graph) {
            if self.handle_graph_key(key) {
                self.close_detail();
            }
            return;
        }
        if matches!(self.detail.view, Some(super::DetailView::Image(_))) {
            match key.code {
                KeyCode::Esc | KeyCode::Enter | KeyCode::Char('q') => self.close_detail(),
                KeyCode::Char('o') => self.open_image_externally(),
                _ => {}
            }
            return;
        }
        if self.handle_thread_key(key) {
            return;
        }
        if matches!(self.detail.view, Some(super::DetailView::Plan(_)))
            && key.code == KeyCode::Char('s')
        {
            self.show_plan_source();
            return;
        }
        let page = self.detail_page_rows();
        match key.code {
            KeyCode::Esc | KeyCode::Enter | KeyCode::Char('q') => self.close_detail(),
            KeyCode::Up | KeyCode::Char('k') => self.scroll_detail_up(1),
            KeyCode::Down | KeyCode::Char('j') => self.scroll_detail_down(1),
            KeyCode::PageUp => self.scroll_detail_up(page),
            KeyCode::PageDown | KeyCode::Char(' ') => self.scroll_detail_down(page),
            KeyCode::Home | KeyCode::Char('g') => self.scroll_detail_up(usize::MAX),
            KeyCode::End | KeyCode::Char('G') => self.scroll_detail_down(usize::MAX),
            _ => {}
        }
    }

    /// History for the current prompt: commands at the terminal prompt,
    /// messages otherwise.
    pub(super) fn history(&mut self) -> &mut InputHistory {
        if self.terminal_mode {
            &mut self.input.command_history
        } else {
            &mut self.input.history
        }
    }

    /// Get the next visible panel when Tab is pressed.
    fn next_panel_focus(&self) -> PanelFocus {
        const CYCLE: [PanelFocus; 4] = [
            PanelFocus::Chat,
            PanelFocus::Records,
            PanelFocus::Sandbox,
            PanelFocus::Swarm,
        ];
        let current = CYCLE.iter().position(|&p| p == self.focus).unwrap_or(0);
        (1..CYCLE.len())
            .map(|step| CYCLE[(current + step) % CYCLE.len()])
            .find(|&panel| self.panel_visible(panel))
            .unwrap_or(PanelFocus::Chat)
    }

    pub(super) fn panel_visible(&self, panel: PanelFocus) -> bool {
        match panel {
            PanelFocus::Chat => true,
            PanelFocus::Records => self.record_panel_visible(),
            PanelFocus::Sandbox => self.sandbox_panel_visible(),
            PanelFocus::Swarm => self.swarm_panel_visible(),
        }
    }

    /// Ask the event loop to run the oldest queued message of the agent on
    /// screen now, cancelling its running turn.
    fn send_queued_now(&mut self) {
        if let Some(tx) = &self.link.event_tx {
            let _ = tx.try_send(UiEvent::SendQueuedNow(self.active_agent_id.clone()));
        }
        self.notifications.current = Some((
            "Sending the queued message now".to_string(),
            NotificationType::Success,
        ));
    }
}
