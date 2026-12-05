//! Keys while SWARM keeps the input box away (`App::input_hidden`), as
//! TERMINAL keeps it away: the box comes back before anything is typed,
//! sent or deleted, so a draft is never changed unseen.
//!
//! - Esc goes back to CHAT and the box, as it leaves TERMINAL; a
//!   maximized to-do drawer is put back first, as there.
//! - Enter, Backspace, Delete and a line break bring the box back and are
//!   used up: the draft shows before it is sent or cut.
//! - A character or a paste brings the box back and goes into it, so the
//!   keys are the input's again (`$` on an empty line still opens
//!   TERMINAL).
//! - Any other key bound for the hidden input does nothing, but PageUp
//!   and PageDown, which scroll the tree.

use crate::app::line_edit::is_newline_key;
use crate::app::{App, ChatTab};
use crossterm::event::{KeyCode, KeyEvent, KeyModifiers};

/// What a key does to the minimized input.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum HiddenKey {
    /// Not the minimized input's: the key goes on as it would
    Pass,
    /// The box came back and the key is used up
    Restored,
    /// The box came back and the key goes on into it
    RestoredTyping,
}

impl App {
    /// Bring the input box back for `key` while it is minimized on SWARM;
    /// see the module doc for which keys do.
    pub(super) fn hidden_input_key(&mut self, key: KeyEvent) -> HiddenKey {
        // The queue panel, given the keys, keeps them as on any tab.
        if !self.input_hidden() || self.queue_selected().is_some() {
            return HiddenKey::Pass;
        }
        let typing = !key
            .modifiers
            .intersects(KeyModifiers::CONTROL | KeyModifiers::ALT | KeyModifiers::SUPER);
        let outcome = match key.code {
            KeyCode::Esc if self.esc_restores_todo_drawer(key) => return HiddenKey::Restored,
            KeyCode::Esc | KeyCode::Enter | KeyCode::Backspace | KeyCode::Delete => {
                HiddenKey::Restored
            }
            _ if is_newline_key(key) => HiddenKey::Restored,
            KeyCode::Char(_) if typing => HiddenKey::RestoredTyping,
            _ if super::is_paste_key(key) => HiddenKey::RestoredTyping,
            _ => return HiddenKey::Pass,
        };
        self.show_chat_tab(ChatTab::Chat);
        outcome
    }

    /// Whether `key`, bound for the input, is dropped because the input
    /// is minimized: all but PageUp and PageDown, which scroll SWARM.
    pub(super) fn drops_hidden_input_key(&self, key: KeyEvent) -> bool {
        self.input_hidden() && !matches!(key.code, KeyCode::PageUp | KeyCode::PageDown)
    }
}
