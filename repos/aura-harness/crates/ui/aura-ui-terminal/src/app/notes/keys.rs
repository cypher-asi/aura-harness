//! The keyboard in Notes.
//!
//! - **List:** Up and Down (`k`, `j`) pick a row; Enter or Right opens a
//!   note, opens or folds a root or folder, shows a person, topic or
//!   agent; Left folds; `/` searches; `n` makes a note where the pick
//!   is, `N` a folder; `r` renames, `m` moves, Delete trashes and `z`
//!   brings the last trashed back; `s` on a root turns its sync with
//!   textcat's cloud on or off; Tab goes to the note; Esc goes Home.
//! - **Search:** typing searches as Enter is pressed; Esc clears it.
//! - **A field** (rename, new folder, move): Enter does it, Esc drops it.
//! - **The note:** Esc or Tab go back to the list.
//!
//! Alt+Shift+N brings Notes to the front from anywhere (`app::shell`).

use super::rows::NotesRow;
use super::{App, Field, FieldPurpose, NotesFocus};
use aura_core_notes::{NotePath, NoteRef, RootId};
use aura_ui::events::NotesRequest;
use crossterm::event::{KeyCode, KeyEvent, KeyModifiers};

impl App {
    /// Handle `key` while Notes is in front.
    pub(crate) fn notes_key(&mut self, key: KeyEvent) {
        self.shell.notes.failure = None;
        // Esc drops a drag in the list, and only that.
        if key.code == KeyCode::Esc && self.shell.notes.drag.take().is_some() {
            self.request_redraw();
            return;
        }
        let typing_a_name = matches!(
            self.shell.notes.focus,
            NotesFocus::Search | NotesFocus::Field(_)
        );
        if !typing_a_name && self.sidekick_shortcut(key) {
            self.request_redraw();
            return;
        }
        match self.shell.notes.focus.clone() {
            NotesFocus::List => self.notes_list_key(key),
            NotesFocus::Search => self.notes_search_key(key),
            NotesFocus::Field(field) => self.notes_field_key(key, field),
            NotesFocus::Editor => self.notes_editor_key(key),
            NotesFocus::Sidekick => self.sidekick_key(key),
        }
        self.request_redraw();
    }

    fn notes_list_key(&mut self, key: KeyEvent) {
        let rows = self.shell.notes.rows();
        let row = self.shell.notes.row.min(rows.len().saturating_sub(1));
        let picked = rows.get(row).cloned();
        match key.code {
            KeyCode::Up | KeyCode::Char('k') => self.pick_notes_row(&rows, row, false),
            KeyCode::Down | KeyCode::Char('j') => self.pick_notes_row(&rows, row, true),
            KeyCode::Enter | KeyCode::Right | KeyCode::Char('l') => {
                if let Some(picked) = picked {
                    self.work_notes_row(&picked);
                }
            }
            KeyCode::Left | KeyCode::Char('h') => self.fold_notes_row(picked.as_ref()),
            KeyCode::Char('/') => self.shell.notes.focus = NotesFocus::Search,
            KeyCode::Tab if self.shell.notes.note.is_some() => {
                self.shell.notes.focus = NotesFocus::Editor;
            }
            KeyCode::Esc | KeyCode::Char('q') => {
                self.switch_shell_app(crate::app::shell::ShellApp::Home);
            }
            _ => self.notes_action_key(key, picked.as_ref()),
        }
    }

    /// The list's keys that act on the row picked.
    fn notes_action_key(&mut self, key: KeyEvent, picked: Option<&NotesRow>) {
        let place = self.notes_place(picked);
        match key.code {
            KeyCode::Char('n')
                if key.modifiers.contains(KeyModifiers::CONTROL) || key.modifiers.is_empty() =>
            {
                if let Some((root, folder)) = place {
                    self.notes_request(NotesRequest::Create {
                        root,
                        folder,
                        name: None,
                    });
                }
            }
            KeyCode::Char('N') => {
                if let Some((root, folder)) = place {
                    self.ask_field(FieldPurpose::NewFolder(root, folder), String::new());
                }
            }
            KeyCode::Char('r' | 'm') | KeyCode::F(2) => self.ask_about_row(key.code, picked),
            KeyCode::Delete | KeyCode::Backspace => {
                if let Some(target) = picked.and_then(row_target) {
                    self.notes_request(NotesRequest::Trash(target));
                    self.shell.notes.last_trashed = None;
                    self.shell.notes.awaiting_trash = true;
                }
            }
            KeyCode::Char('x') if matches!(picked, Some(NotesRow::Offer)) => {
                self.answer_offer(false);
            }
            KeyCode::Char('e') => self.toggle_edit_switch(),
            KeyCode::Char('c') => self.ask_send_to_channel(),
            KeyCode::Char('s') => self.notes_sync_key(picked),
            KeyCode::Char('z') => {
                if let Some(id) = self.shell.notes.last_trashed.take() {
                    self.notes_request(NotesRequest::Restore(id));
                }
            }
            _ => {}
        }
    }

    /// Answer the first run's offer to open textcat's notes.
    fn answer_offer(&mut self, accept: bool) {
        if self.shell.notes.offer.take().is_some() {
            self.notes_request(NotesRequest::TextcatOffer { accept });
        }
    }

    /// `r` (or F2) asks for a new name for the row's note or folder, `m`
    /// for where to move it.
    fn ask_about_row(&mut self, code: KeyCode, picked: Option<&NotesRow>) {
        let Some(target) = picked.and_then(row_target) else {
            return;
        };
        if code == KeyCode::Char('m') {
            let folder = target
                .path
                .parent()
                .map(|p| p.to_string())
                .unwrap_or_default();
            let here = format!("{}:{folder}", target.root);
            self.ask_field(FieldPurpose::MoveTo(target), here);
        } else {
            let name = target.path.file_name().to_owned();
            self.ask_field(FieldPurpose::Rename(target), name);
        }
    }

    fn pick_notes_row(&mut self, rows: &[NotesRow], from: usize, down: bool) {
        let next = if down {
            (from + 1..rows.len()).find(|&i| rows[i].pickable())
        } else {
            (0..from).rev().find(|&i| rows[i].pickable())
        };
        if let Some(next) = next {
            self.shell.notes.row = next;
        }
    }

    /// Enter on `row`.
    pub(crate) fn work_notes_row(&mut self, row: &NotesRow) {
        let notes = &mut self.shell.notes;
        match row {
            NotesRow::Search => notes.focus = NotesFocus::Search,
            NotesRow::Offer => self.answer_offer(true),
            NotesRow::CreateNamed(name) => {
                if let Some(root) = notes.roots.first().map(|r| r.id.clone()) {
                    let name = Some(name.clone());
                    self.notes_request(NotesRequest::Create {
                        root,
                        folder: None,
                        name,
                    });
                }
            }
            NotesRow::Note { note, .. } | NotesRow::Hit { note, .. } => {
                notes.focus = NotesFocus::Editor;
                let note = note.clone();
                self.notes_request(NotesRequest::OpenNote(note));
            }
            NotesRow::Root { id, open, .. } => {
                if *open {
                    notes.closed_roots.insert(id.clone());
                } else {
                    notes.closed_roots.remove(id);
                }
            }
            NotesRow::Folder { note, open, .. } => {
                if *open {
                    notes.open_folders.remove(note);
                } else {
                    notes.open_folders.insert(note.clone());
                }
            }
            NotesRow::Entity(entity) => {
                let key = entity.key.clone();
                self.notes_request(NotesRequest::Entity(key));
            }
            NotesRow::Heading(_) | NotesRow::Info(_) => {}
        }
        self.ask_missing_folders();
    }

    fn fold_notes_row(&mut self, row: Option<&NotesRow>) {
        if let Some(
            row @ (NotesRow::Root { open: true, .. } | NotesRow::Folder { open: true, .. }),
        ) = row
        {
            let row = row.clone();
            self.work_notes_row(&row);
        }
    }

    /// A click on list row `index`: pick it and do what Enter does.
    pub(crate) fn click_notes_row(&mut self, index: usize) {
        let rows = self.shell.notes.rows();
        let Some(row) = rows.get(index).filter(|row| row.pickable()).cloned() else {
            return;
        };
        self.shell.notes.row = index;
        self.shell.notes.focus = super::NotesFocus::List;
        self.work_notes_row(&row);
        self.request_redraw();
    }

    /// Where a new note or folder goes for the row picked: its folder, or
    /// the first root.
    fn notes_place(&self, picked: Option<&NotesRow>) -> Option<(RootId, Option<NotePath>)> {
        match picked {
            Some(NotesRow::Root { id, .. }) => Some((id.clone(), None)),
            Some(NotesRow::Folder { note, .. }) => {
                Some((note.root.clone(), Some(note.path.clone())))
            }
            Some(NotesRow::Note { note, depth }) if *depth > 0 => {
                Some((note.root.clone(), note.path.parent()))
            }
            _ => self
                .shell
                .notes
                .roots
                .first()
                .map(|root| (root.id.clone(), None)),
        }
    }

    fn ask_field(&mut self, purpose: FieldPurpose, text: String) {
        self.shell.notes.focus = NotesFocus::Field(Field { purpose, text });
    }

    fn notes_search_key(&mut self, key: KeyEvent) {
        let notes = &mut self.shell.notes;
        match key.code {
            KeyCode::Enter => {
                let query = notes.query.trim().to_owned();
                notes.focus = NotesFocus::List;
                notes.row = 1;
                if !query.is_empty() {
                    self.notes_request(NotesRequest::Search(query));
                }
            }
            KeyCode::Esc => {
                notes.query.clear();
                notes.search = None;
                notes.focus = NotesFocus::List;
            }
            KeyCode::Down | KeyCode::Tab => notes.focus = NotesFocus::List,
            KeyCode::Backspace => {
                notes.query.pop();
            }
            KeyCode::Char(c) if !key.modifiers.contains(KeyModifiers::CONTROL) => {
                notes.query.push(c);
            }
            _ => {}
        }
    }

    fn notes_field_key(&mut self, key: KeyEvent, mut field: Field) {
        match key.code {
            KeyCode::Enter => {
                self.shell.notes.focus = NotesFocus::List;
                self.finish_field(field);
            }
            KeyCode::Esc => self.shell.notes.focus = NotesFocus::List,
            KeyCode::Tab => {
                super::send::next_choice(&mut field);
                self.shell.notes.focus = NotesFocus::Field(field);
            }
            KeyCode::Backspace => {
                field.text.pop();
                self.shell.notes.focus = NotesFocus::Field(field);
            }
            KeyCode::Char(c) if !key.modifiers.contains(KeyModifiers::CONTROL) => {
                field.text.push(c);
                self.shell.notes.focus = NotesFocus::Field(field);
            }
            _ => {}
        }
    }

    fn finish_field(&mut self, field: Field) {
        if let FieldPurpose::SendTo { note, choices } = &field.purpose {
            self.send_note_to_channel(note, choices, &field.text);
            return;
        }
        let text = field.text.trim().to_owned();
        if text.is_empty() {
            return;
        }
        let request = match field.purpose {
            FieldPurpose::Rename(note) => NotesRequest::Rename { note, name: text },
            FieldPurpose::NewFolder(root, parent) => NotesRequest::CreateFolder {
                root,
                parent,
                name: text,
            },
            FieldPurpose::SyncLibrary(root) => NotesRequest::SetSync {
                root,
                library: Some(text),
            },
            FieldPurpose::SendTo { .. } => return,
            FieldPurpose::MoveTo(note) => match parse_place(&text) {
                Some((root, folder)) => NotesRequest::Move { note, root, folder },
                None => {
                    self.shell.notes.failure = Some(format!("{text:?} isn't root:folder"));
                    return;
                }
            },
        };
        self.notes_request(request);
    }

    fn notes_editor_key(&mut self, key: KeyEvent) {
        if matches!(key.code, KeyCode::Esc | KeyCode::Tab | KeyCode::BackTab) {
            self.shell.notes.focus = NotesFocus::List;
            return;
        }
        self.note_editor_key(key);
    }
}

/// The note or folder a row names, for rename, move and trash.
fn row_target(row: &NotesRow) -> Option<NoteRef> {
    match row {
        NotesRow::Note { note, .. }
        | NotesRow::Folder { note, .. }
        | NotesRow::Hit { note, .. } => Some(note.clone()),
        _ => None,
    }
}

/// `root:folder` (or `root:` for its top) read back.
pub(crate) fn parse_place(text: &str) -> Option<(RootId, Option<NotePath>)> {
    let (root, folder) = text.split_once(':')?;
    let root = RootId::new(root.trim()).ok()?;
    let folder = folder.trim();
    if folder.is_empty() {
        return Some((root, None));
    }
    NotePath::new(folder).ok().map(|path| (root, Some(path)))
}
