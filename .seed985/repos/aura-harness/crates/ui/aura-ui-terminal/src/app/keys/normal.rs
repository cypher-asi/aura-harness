//! Keys in normal mode (idle or processing): the prompt's menus, global
//! shortcuts, the view in the chat panel while nothing is typed, then the
//! chat input. No panel holds the keys: the other panels work with the
//! mouse.

use super::hidden_input::HiddenKey;
use crate::app::line_edit::is_newline_key;
use crate::app::{AgentsTab, App, ChatTab};
use crate::{events::UiEvent, terminal::KeyResult};
use crossterm::event::{KeyCode, KeyEvent, KeyModifiers};

impl App {
    /// Handle key in normal mode.
    pub(super) fn handle_normal_key(&mut self, key: KeyEvent) -> KeyResult {
        if let Some(result) = self.prompt_overlay_key(key) {
            return result;
        }
        if self.global_shortcut_key(key) || self.alt_shortcut_key(key) || self.center_view_key(key)
        {
            return KeyResult::continue_running();
        }
        if self.drops_hidden_input_key(key) {
            return KeyResult::continue_running();
        }
        self.handle_chat_key(key)
    }

    /// Pending confirmations, line breaks, the mention and slash menus,
    /// the queue and the terminal prompt toggle, in that order.
    fn prompt_overlay_key(&mut self, key: KeyEvent) -> Option<KeyResult> {
        if self.handle_pending_delete(key)
            || self.handle_pending_remove_project(key)
            || self.handle_pending_archive_channel(key)
            || self.handle_pending_agent_action(key)
            || self.handle_pending_clear_queue_history(key)
            || self.handle_pending_runner_move(key)
            || self.handle_pending_kill(key)
            || self.handle_pending_queue_delete(key)
        {
            return Some(KeyResult::continue_running());
        }
        // Before the menus and the queue: keys bound for an input
        // minimized on SWARM bring the box back first.
        if self.hidden_input_key(key) == HiddenKey::Restored {
            return Some(KeyResult::continue_running());
        }
        // Before the menus, which take Enter to pick a row: a line break
        // is never a pick or a send.
        if self.insert_newline_key(key) {
            return Some(KeyResult::continue_running());
        }
        if let Some(result) = self.handle_mention_menu_key(key) {
            return Some(result);
        }
        if let Some(result) = self.handle_slash_menu_key(key) {
            return Some(result);
        }
        if let Some(result) = self.handle_review_edit_key(key) {
            return Some(result);
        }
        if let Some(result) = self.handle_queue_key(key) {
            return Some(result);
        }
        if self.esc_restores_todo_drawer(key) || self.esc_closes_member_chat(key) {
            return Some(KeyResult::continue_running());
        }
        if self.toggle_terminal_mode(key) {
            return Some(KeyResult::continue_running());
        }
        None
    }

    /// Shift+Tab and the Ctrl shortcuts. Returns whether the key was used.
    fn global_shortcut_key(&mut self, key: KeyEvent) -> bool {
        if key.code == KeyCode::BackTab {
            if let Some(tx) = &self.link.event_tx {
                let _ = tx.try_send(UiEvent::CycleApproval(self.active_agent_id.clone()));
            }
            return true;
        }
        if key.modifiers.contains(KeyModifiers::CONTROL) && key.code == KeyCode::Char('n') {
            self.browse_new_project();
            return true;
        }
        if key.modifiers.contains(KeyModifiers::CONTROL) && key.code == KeyCode::Char('o') {
            self.toggle_all_activity();
            return true;
        }
        if crate::app::paste_routes::is_paste_key(key) {
            self.request_paste();
            return true;
        }
        if key.modifiers.contains(KeyModifiers::CONTROL) && key.code == KeyCode::Char('g') {
            self.edit_input_in_editor();
            return true;
        }
        if key.modifiers.contains(KeyModifiers::CONTROL) && key.code == KeyCode::Char('t') {
            self.stop_command();
            return true;
        }
        false
    }

    /// Alt+Up/Down switch agents, Alt+T cycles thinking and Alt+digit
    /// opens an agents tab. Returns whether the key was used.
    fn alt_shortcut_key(&mut self, key: KeyEvent) -> bool {
        if !key.modifiers.contains(KeyModifiers::ALT) {
            return false;
        }
        match key.code {
            KeyCode::Up => self.switch_agent_by(-1),
            KeyCode::Down => self.switch_agent_by(1),
            KeyCode::Char('t') => self.cycle_thinking(),
            KeyCode::Char('a') => self.request_attach(),
            // The to-do drawer's history of closed items, its next page,
            // its first view again and its rows.
            KeyCode::Char('h') => return self.toggle_todo_history(),
            KeyCode::Char('m') => return self.load_more_todos(),
            KeyCode::Char('l') => return self.show_less_todos(),
            KeyCode::PageUp => return self.page_todo_drawer(false),
            KeyCode::PageDown => return self.page_todo_drawer(true),
            KeyCode::Char(digit) => {
                let Some(tab) = AgentsTab::numbered(digit) else {
                    return false;
                };
                self.show_agents_tab(tab);
            }
            _ => return false,
        }
        true
    }

    /// Keys of the view in the chat panel while nothing is typed: Shift+
    /// Left/Right between the chat's tabs, then GRAPH and TIME, a
    /// benchmark or its form, and LOG. Once something is typed the input
    /// takes them, except Enter, which fills the benchmark form's field
    /// with the text. Returns whether the key was used.
    fn center_view_key(&mut self, key: KeyEvent) -> bool {
        let empty = self.input.text.is_empty();
        if empty
            && key.modifiers.contains(KeyModifiers::SHIFT)
            && matches!(key.code, KeyCode::Left | KeyCode::Right)
        {
            self.shift_chat_tab(key.code == KeyCode::Right);
            return true;
        }
        if empty
            && matches!(self.chat_tab(), ChatTab::Graph | ChatTab::Time)
            && self.handle_flow_key(key)
        {
            return true;
        }
        if self.bench_app() {
            if key.code == KeyCode::Enter && key.modifiers.is_empty() && self.bench_fill_field() {
                return true;
            }
            if empty && self.handle_bench_key(key) {
                return true;
            }
        }
        empty
            && self.chat_tab() == ChatTab::Log
            && self.detail.view.is_none()
            && self.handle_log_key(key)
    }

    /// Shift+Enter, or Alt+Enter or Ctrl+J, breaks the line at the cursor
    /// in the chat or terminal prompt, empty line or not. The one exception
    /// is an empty line while the chat panel shows GRAPH, TIME or LOG:
    /// those tabs keep the key for their rows (Shift+Enter opens agent
    /// cards on GRAPH). Returns whether the key was used.
    fn insert_newline_key(&mut self, key: KeyEvent) -> bool {
        let tab_owns_keys = !matches!(self.chat_tab(), ChatTab::Chat | ChatTab::Terminal);
        let prompt_owns_keys =
            self.queue_selected().is_none() && (!self.input.text.is_empty() || !tab_owns_keys);
        if !(is_newline_key(key) && prompt_owns_keys) {
            return false;
        }
        self.insert_newline();
        self.input.reset_slash_menu();
        true
    }

    /// `$` on an empty line opens the TERMINAL tab; Esc goes back to CHAT.
    /// Backspace is the prompt's alone, as in a terminal: on an empty line
    /// it deletes nothing and stays. Returns whether the key was used.
    fn toggle_terminal_mode(&mut self, key: KeyEvent) -> bool {
        let entering = !self.terminal_mode
            && key.code == KeyCode::Char('$')
            && !key
                .modifiers
                .intersects(KeyModifiers::CONTROL | KeyModifiers::ALT)
            && self.input.text.is_empty();
        let leaving = self.terminal_mode && key.code == KeyCode::Esc;
        if !(entering || leaving) {
            return false;
        }
        self.show_chat_tab(if entering {
            ChatTab::Terminal
        } else {
            ChatTab::Chat
        });
        true
    }
}
