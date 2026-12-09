//! The note in the main panel, read as it stands: the keys that scroll
//! it. Editing comes with the editor component.

use super::App;
use crossterm::event::{KeyCode, KeyEvent};

/// Rows a page key moves.
const PAGE: usize = 20;

impl App {
    /// A key while the note has the keys.
    pub(crate) fn note_editor_key(&mut self, key: KeyEvent) {
        if let Some(keep_mine) = conflict_answer(key.code) {
            let conflicted = self
                .shell
                .notes
                .note
                .as_ref()
                .filter(|open| open.conflict.is_some());
            if let Some(note) = conflicted.map(|open| open.view.note.clone()) {
                self.notes_request(aura_ui::events::NotesRequest::Resolve { note, keep_mine });
                return;
            }
        }
        let notes = &mut self.shell.notes;
        let lines = notes
            .note
            .as_ref()
            .map_or(0, |open| open.text.lines().count());
        let scroll = &mut notes.scroll;
        match key.code {
            KeyCode::Up | KeyCode::Char('k') => *scroll = scroll.saturating_sub(1),
            KeyCode::Down | KeyCode::Char('j') => *scroll = (*scroll + 1).min(lines),
            KeyCode::PageUp => *scroll = scroll.saturating_sub(PAGE),
            KeyCode::PageDown => *scroll = (*scroll + PAGE).min(lines),
            KeyCode::Home => *scroll = 0,
            _ => {}
        }
    }
}

/// `K` keeps the editor's text in a conflict, `T` takes the file's.
const fn conflict_answer(code: KeyCode) -> Option<bool> {
    match code {
        KeyCode::Char('K') => Some(true),
        KeyCode::Char('T') => Some(false),
        _ => None,
    }
}
