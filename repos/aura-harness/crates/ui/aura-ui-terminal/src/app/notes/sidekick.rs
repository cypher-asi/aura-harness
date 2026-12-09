//! The sidekick column right of the note: a chat with an Aura agent
//! about the note (SIDEKICK), or what is known of the note (DETAILS).
//!
//! A chat is an instance of the built-in `sidekick` agent tied to the
//! note (`NotesRequest::NewChat`). While Notes shows one, that agent is
//! the agent on screen, its conversation drawn in the column; the agent
//! Home showed comes back when Notes is left.
//!
//! - Ctrl+K opens the note's last chat, or starts one, and takes the
//!   keys there; Esc or Tab go back to the note.
//! - In the chat: typing goes to the chat's own input box under it (so
//!   the desktop draws it natively, with its caret, selection, input
//!   method and attachments), Enter sends it, Ctrl+T attaches the note
//!   to the next message (64 KiB at most), and Ctrl+E lets the sidekick
//!   edit the note or stops it. The draft is the chat agent's own.
//! - Ctrl+D switches SIDEKICK and DETAILS.

use super::{App, NotesFocus};
use aura_core_notes::attach::attach_block;
use aura_ui::events::NotesRequest;
use crossterm::event::{KeyCode, KeyEvent, KeyModifiers};

/// What the column shows.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub(crate) enum SideTab {
    /// The chat with the sidekick
    #[default]
    Sidekick,
    /// The note's details
    Details,
}

/// The column's own state.
#[derive(Debug, Default)]
pub(crate) struct Sidekick {
    pub(crate) tab: SideTab,
    /// The chat on screen (agent id, hex)
    pub(crate) chat: Option<String>,
    /// A chat was asked for and isn't there yet
    pub(crate) awaiting: bool,
    /// The agent Home showed before a chat took the screen
    pub(crate) home_agent: Option<String>,
    /// Whether the next message carries the note
    pub(crate) attach: bool,
    /// A quote of the note's selection for the chat's input box, waiting
    /// for the chat to show (the toolbar's Ask)
    pub(crate) quote: Option<String>,
    /// Where the column was drawn last
    pub(crate) area: Option<ratatui::layout::Rect>,
    /// The open note's revisions, newest first, once asked for
    pub(crate) revisions: Vec<aura_core_notes::listing::Revision>,
}

impl App {
    /// Ctrl+K, Ctrl+D and Ctrl+T, wherever Notes has the keys; whether
    /// `key` was one.
    pub(crate) fn sidekick_shortcut(&mut self, key: KeyEvent) -> bool {
        if !key.modifiers.contains(KeyModifiers::CONTROL) {
            return false;
        }
        match key.code {
            KeyCode::Char('k') => self.open_sidekick(),
            KeyCode::Char('d') => self.flip_side_tab(),
            KeyCode::Char('r') => self.restore_newest_revision(),
            KeyCode::Char('s' | 'S') if key.modifiers.contains(KeyModifiers::SHIFT) => {
                self.ask_send_to_channel();
            }
            KeyCode::Char('t') if self.shell.notes.note.is_some() => {
                let side = &mut self.shell.notes.side;
                side.attach = !side.attach;
            }
            _ => return false,
        }
        true
    }

    /// SIDEKICK to DETAILS and back; DETAILS asks for the revisions.
    fn flip_side_tab(&mut self) {
        let side = &mut self.shell.notes.side;
        side.tab = match side.tab {
            SideTab::Sidekick => SideTab::Details,
            SideTab::Details => SideTab::Sidekick,
        };
        let details = side.tab == SideTab::Details;
        if let Some(note) = self.shell.notes.note.as_ref().filter(|_| details) {
            let note = note.view.note.clone();
            self.notes_request(NotesRequest::Revisions(note));
        }
    }

    /// Ctrl+R in DETAILS: put the newest revision back (the text it
    /// replaces is kept as a revision first).
    fn restore_newest_revision(&mut self) {
        let notes = &self.shell.notes;
        if notes.side.tab != SideTab::Details {
            return;
        }
        let newest = notes.side.revisions.first().map(|r| r.at_ms);
        if let (Some(open), Some(at_ms)) = (&notes.note, newest) {
            let note = open.view.note.clone();
            self.notes_request(NotesRequest::RestoreRevision { note, at_ms });
        }
    }

    /// Show the note's last chat, or start one, and give it the keys.
    pub(super) fn open_sidekick(&mut self) {
        let Some(open) = self.shell.notes.note.as_ref() else {
            return;
        };
        let note = open.view.note.clone();
        let last = open.view.chats.last().cloned();
        let notes = &mut self.shell.notes;
        notes.side.tab = SideTab::Sidekick;
        notes.focus = NotesFocus::Sidekick;
        match last {
            Some(agent) => self.show_chat(agent),
            None => {
                self.shell.notes.side.awaiting = true;
                self.notes_request(NotesRequest::NewChat(note));
            }
        }
    }

    /// Put chat `agent` on screen, keeping the agent Home showed.
    pub(crate) fn show_chat(&mut self, agent: String) {
        let home = self.active_agent_id.clone();
        let side = &mut self.shell.notes.side;
        side.awaiting = false;
        if side.home_agent.is_none() && side.chat.as_deref() != Some(home.as_str()) {
            side.home_agent = Some(home);
        }
        side.chat = Some(agent.clone());
        self.request_agent_switch(agent);
        self.take_sidekick_quote();
    }

    /// Notes is left: Home gets its agent back.
    pub(crate) fn restore_home_agent(&mut self) {
        let side = &mut self.shell.notes.side;
        side.chat = None;
        if let Some(home) = side.home_agent.take() {
            if !home.is_empty() {
                self.request_agent_switch(home);
            }
        }
    }

    /// A key while the chat has the keys: the chat's own input box takes
    /// it (editing, history, paste), but for Esc and Tab, which go back
    /// to the note, Ctrl+E, and Enter, which sends.
    pub(crate) fn sidekick_key(&mut self, key: KeyEvent) {
        let ctrl = key.modifiers.contains(KeyModifiers::CONTROL);
        match key.code {
            KeyCode::Esc | KeyCode::Tab | KeyCode::BackTab => {
                self.shell.notes.focus = NotesFocus::Editor;
            }
            KeyCode::Enter if key.modifiers.is_empty() => self.send_to_sidekick(),
            KeyCode::Char('e') if ctrl => self.toggle_edit_switch(),
            _ if crate::app::paste_routes::is_paste_key(key) => self.request_paste(),
            _ => {
                let _ = self.handle_chat_key(key);
            }
        }
    }

    /// Whether the note's chat is on screen in the sidekick column.
    pub(crate) fn sidekick_chat_shown(&self) -> bool {
        let side = &self.shell.notes.side;
        self.shell_app() == crate::app::shell::ShellApp::Notes
            && side.tab == SideTab::Sidekick
            && self.shell.notes.note.is_some()
            && side.chat.as_deref() == Some(self.active_agent_id.as_str())
    }

    /// What the chat's input box says under it in the sidekick column:
    /// whether the note goes with the next message and may be edited.
    pub(crate) fn sidekick_input_hint(&self) -> Option<String> {
        if !self.sidekick_chat_shown() {
            return None;
        }
        let open = self.shell.notes.note.as_ref()?;
        let attach = if self.shell.notes.side.attach {
            format!("\u{1f4ce} {} attached", open.view.note.path.file_name())
        } else {
            "Ctrl+T attach".to_owned()
        };
        let edit = if open.view.edit_switch {
            "may edit"
        } else {
            "read only"
        };
        Some(format!(" {attach} \u{b7} Ctrl+E {edit} \u{b7} Esc note "))
    }

    /// "Let the sidekick edit this note", flipped.
    pub(crate) fn toggle_edit_switch(&mut self) {
        let Some(open) = self.shell.notes.note.as_ref() else {
            return;
        };
        let note = open.view.note.clone();
        let on = !open.view.edit_switch;
        self.notes_request(NotesRequest::SetEditSwitch { note, on });
    }

    /// Send what the chat's input holds, with the note when attached, to
    /// the chat on screen.
    fn send_to_sidekick(&mut self) {
        let typed = self.input.text.trim().to_owned();
        if typed.is_empty() || !self.sidekick_chat_shown() {
            return;
        }
        let draft = std::mem::take(&mut self.input.text);
        self.input.cursor_pos = 0;
        self.history().add(&draft);
        let mut text = typed;
        if std::mem::take(&mut self.shell.notes.side.attach) {
            if let Some(open) = &self.shell.notes.note {
                let block = attach_block(open.view.note.path.file_name(), open.editor.text());
                text = format!("{block}\n\n{text}");
            }
        }
        self.scroll_chat_to_bottom();
        self.send_to_agent_on_screen(text);
    }
}
