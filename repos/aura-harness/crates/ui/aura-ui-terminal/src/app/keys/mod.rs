//! Key event handling for the App.

mod chat;
mod hidden_input;
mod modal;
mod normal;

use super::agent_views::input_is_prompt_answer;
use super::paste_routes::is_paste_key;
use super::{App, AppState, Dialog, ModalKind, NotificationType};
use crate::{events::UiEvent, input::InputHistory, terminal::KeyResult};
use crossterm::event::{KeyCode, KeyEvent, KeyModifiers};

/// Ctrl+X, or Cmd+X (Super): cut the input's selection.
fn is_cut_key(key: KeyEvent) -> bool {
    key.modifiers
        .intersects(KeyModifiers::CONTROL | KeyModifiers::SUPER)
        && key.code == KeyCode::Char('x')
}

/// Ctrl+C, or Cmd+C (Super): copy.
fn is_copy_key(key: KeyEvent) -> bool {
    key.modifiers
        .intersects(KeyModifiers::CONTROL | KeyModifiers::SUPER)
        && key.code == KeyCode::Char('c')
}

impl App {
    /// Keys a field takes before anything else: the open text menu over
    /// the channel form, and cut, copy and paste in a field. Returns
    /// whether one took the key.
    fn field_key_first(&mut self, key: KeyEvent) -> bool {
        (self.menu_over_form() && self.handle_context_menu_key(key))
            || self.field_clipboard_key(key)
    }

    /// Cut, copy and paste in the field the keys go to: Ctrl+X and
    /// Ctrl+C on its selection, Ctrl+V into it. Returns whether the key
    /// was one of them there.
    fn field_clipboard_key(&mut self, key: KeyEvent) -> bool {
        let Some(id) = self.focused_field() else {
            return false;
        };
        if is_paste_key(key) {
            self.request_paste();
            return true;
        }
        (is_cut_key(key) && self.cut_field_selection(id))
            || (is_copy_key(key) && self.copy_field_selection(id))
    }

    /// What every key does first: the notice and the screen's selection
    /// go, and a drag of a line's text ends, as the key may change it.
    fn begin_key(&mut self) {
        self.notifications.show(None);
        self.clear_selection();
        self.input.drag = None;
        self.end_field_drag();
    }

    /// Handle a key event.
    pub fn handle_key(&mut self, key: KeyEvent) -> KeyResult {
        // Esc during a drag puts the list back and is used up.
        if key.code == KeyCode::Esc && self.cancel_reorder() {
            return KeyResult::continue_running();
        }
        self.begin_key();
        if self.grok_sign_in_key(key) {
            return KeyResult::continue_running();
        }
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

        if self.field_key_first(key) {
            return KeyResult::continue_running();
        }
        if let Some(modal) = self.modal() {
            self.modal_key(modal, key);
            return KeyResult::continue_running();
        }
        if self.context_menu.is_some() && self.handle_context_menu_key(key) {
            return KeyResult::continue_running();
        }
        if self.group_rename_key(key) || self.list_search_key(key) {
            return KeyResult::continue_running();
        }
        if self.screen_key(key) {
            return KeyResult::continue_running();
        }
        if is_cut_key(key) && self.input_selection().is_some() {
            self.cut_input_selection();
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

    /// A key for what fills the screen: the shell's dock shortcuts first,
    /// then the TERMINAL tab's shell while it shows, a workflow's or the
    /// Integrations page's. Returns whether one took it.
    fn screen_key(&mut self, key: KeyEvent) -> bool {
        self.shell_key(key)
            || self.pty_key(key)
            || self.workflow_key(key)
            || self.integration_page_key(key)
    }

    /// A key for the modal on top, which takes every key while it is open.
    fn modal_key(&mut self, modal: ModalKind, key: KeyEvent) {
        match modal {
            ModalKind::Power => self.power_key(key),
            ModalKind::Approval => self.handle_approval_key(key),
            ModalKind::Dialog(
                Dialog::Help | Dialog::Plan | Dialog::MergeEntry | Dialog::MemberCard,
            ) => {
                self.help_key(key);
            }
            ModalKind::Dialog(Dialog::ProjectInfo | Dialog::Context) => self.close_dialog(),
            ModalKind::Dialog(Dialog::ModelSelector) => self.handle_model_selector_key(key),
            ModalKind::Dialog(Dialog::FolderPicker) => self.handle_folder_picker_key(key),
            ModalKind::Dialog(Dialog::Form) => self.handle_form_key(key),
            ModalKind::Dialog(Dialog::Image) => self.image_viewer_key(key),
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
            AppState::AttachPath => self.handle_attach_path_key(key),
            _ => self.handle_normal_key(key),
        }
    }

    /// Handle key while a record or file covers the chat panel. A file
    /// takes vim keys; on a record, Esc, `q` or Enter closes it and the
    /// rest scroll it.
    fn handle_detail_key(&mut self, key: KeyEvent) {
        let screen = self.detail_screen();
        if super::file_view::is_play_key(key) && self.play_open_media() {
            return;
        }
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

    /// Ask the event loop to run the oldest queued message of the agent on
    /// screen now, cancelling its running turn.
    fn send_queued_now(&mut self) {
        if let Some(tx) = &self.link.event_tx {
            let _ = tx.try_send(UiEvent::SendQueuedNow(self.active_agent_id.clone()));
        }
        self.notifications.show(Some((
            "Sending the queued message now".to_string(),
            NotificationType::Success,
        )));
    }
}
