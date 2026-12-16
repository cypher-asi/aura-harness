//! The Notes app (`docs/notes.md`): in the dock right of Home. The left
//! panel lists the notes (search, Recent, each root's folder tree,
//! people, topics and agents), the main panel shows the note open.
//!
//! What it shows comes from the session's Notes service as
//! `UiCommand::Notes` ([`App::notes_update`]); what the user does goes
//! back as `UiEvent::Notes` ([`App::notes_request`]). Coming to Notes asks
//! for everything once (`Open`); leaving it saves every note (`Flush`).
//!
//! - [`rows`]: the left panel's rows, built from what the service sent.
//! - [`keys`]: the keyboard in the list, the search field and the
//!   editor.

pub(crate) mod drag;
mod editor;
mod ghost;
pub(crate) mod ime;
mod keys;
pub(crate) mod preview;
pub(crate) mod rows;
pub(crate) mod send;
pub(crate) mod shown;
pub(crate) mod sidekick;
mod sync;
pub(crate) mod toolbar;

#[cfg(test)]
mod tests;

pub(crate) use rows::NotesRow;

use super::App;
use aura_core_notes::listing::{EntitySummary, TrashEntry, TreeEntry};
use aura_core_notes::settings::NotesSettings;
use aura_core_notes::{FileBody, NotePath, NoteRef, RootId};
use aura_ui::events::{
    EntityDetail, NotesRequest, NotesSearch, NotesUpdate, OpenedNoteView, RootSync, RootView,
    UiEvent,
};
use std::collections::{HashMap, HashSet};

/// Which part of Notes takes the keys.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub(crate) enum NotesFocus {
    /// The list of notes
    #[default]
    List,
    /// The search field at the list's top
    Search,
    /// A name being typed: a rename, a new folder, a move
    Field(Field),
    /// The note open in the main panel
    Editor,
    /// The sidekick's chat
    Sidekick,
}

/// A one-line field Notes asks for, and what it is for.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Field {
    /// What Enter does with the text
    pub(crate) purpose: FieldPurpose,
    /// The text typed
    pub(crate) text: String,
}

/// What a field's text is for.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum FieldPurpose {
    /// A new name for this note or folder
    Rename(NoteRef),
    /// A new folder in this folder of this root (its top when `None`)
    NewFolder(RootId, Option<NotePath>),
    /// Where to move this note: `root:folder`, or `root:` for its top
    MoveTo(NoteRef),
    /// The cloud library this root syncs with, by name
    SyncLibrary(RootId),
    /// The channel this note goes to, of these (`send`)
    SendTo {
        note: NoteRef,
        choices: Vec<send::ChannelChoice>,
    },
}

/// The note open in the main panel.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct OpenNote {
    /// What the service sent
    pub(crate) view: OpenedNoteView,
    /// The editor holding its text
    pub(crate) editor: zui::kit::TextAreaState,
    /// Its Markdown laid over the text
    pub(crate) decorations: zui::kit::Decorations,
    /// Whether every edit is on disk
    pub(crate) saved: bool,
    /// The file's text while a conflict waits
    pub(crate) conflict: Option<String>,
    /// Whether the file is gone from disk
    pub(crate) removed: bool,
}

/// What Notes holds between frames.
#[derive(Debug, Default)]
pub(crate) struct NotesState {
    /// Whether `Open` was asked this run
    pub(crate) asked: bool,
    pub(crate) roots: Vec<RootView>,
    /// Each folder read, by root and folder (`None`: the root's top)
    pub(crate) folders: HashMap<(RootId, Option<NotePath>), Vec<TreeEntry>>,
    /// Roots and folders shown open
    pub(crate) open_folders: HashSet<NoteRef>,
    pub(crate) closed_roots: HashSet<RootId>,
    pub(crate) recent: Vec<NoteRef>,
    pub(crate) entities: Vec<EntitySummary>,
    pub(crate) settings: NotesSettings,
    /// The search field's text
    pub(crate) query: String,
    /// What the last search found
    pub(crate) search: Option<NotesSearch>,
    pub(crate) trash: Vec<TrashEntry>,
    /// The entry trashed last, for undo
    pub(crate) last_trashed: Option<String>,
    /// A trash was asked: the next trash list's newest is its entry
    pub(crate) awaiting_trash: bool,
    /// The sidekick column
    pub(crate) side: sidekick::Sidekick,
    /// Where the editor was drawn last
    pub(crate) editor_area: Option<ratatui::layout::Rect>,
    /// The cell of the caret of the field with the keys, as last drawn
    /// (`ime`)
    pub(crate) caret: Option<ratatui::layout::Rect>,
    /// A note or folder being dragged in the list
    pub(crate) drag: Option<drag::ListDrag>,
    /// The selection toolbar's buttons, as last drawn
    pub(crate) toolbar: Vec<(ratatui::layout::Rect, toolbar::ToolbarAction)>,
    pub(crate) note: Option<OpenNote>,
    pub(crate) entity: Option<EntityDetail>,
    /// textcat's roots, while the first run's offer waits
    pub(crate) offer: Option<Vec<std::path::PathBuf>>,
    pub(crate) focus: NotesFocus,
    /// Folders asked for and not read yet
    pub(crate) asked_folders: HashSet<(RootId, Option<NotePath>)>,
    /// The list row picked
    pub(crate) row: usize,
    /// The last thing that went wrong, until the next action
    pub(crate) failure: Option<String>,
    /// Each root's sync, as the service last said
    pub(crate) sync: HashMap<RootId, RootSync>,
}

impl App {
    /// Hand `request` to the session's Notes service.
    pub(crate) fn notes_request(&self, request: NotesRequest) {
        if let Some(tx) = &self.link.event_tx {
            // A full or closed channel means no session to answer; the
            // next action asks again.
            let _ = tx.try_send(UiEvent::Notes(request));
        }
    }

    /// Notes came to the front: ask for everything the first time.
    pub(crate) fn open_notes(&mut self) {
        let notes = &mut self.shell.notes;
        if !notes.asked {
            notes.asked = true;
            self.notes_request(NotesRequest::Open);
        }
    }

    /// Notes went to the back: save every note, and give Home its agent
    /// back.
    pub(crate) fn leave_notes(&mut self) {
        self.notes_request(NotesRequest::Flush);
        self.restore_home_agent();
    }

    /// What the service said.
    pub(crate) fn notes_update(&mut self, update: NotesUpdate) {
        let notes = &mut self.shell.notes;
        match update {
            NotesUpdate::SetRoots(roots) => notes.set_roots(roots),
            NotesUpdate::SetSettings(settings) => notes.settings = settings,
            NotesUpdate::Folder {
                root,
                folder,
                entries,
            } => {
                notes.asked_folders.remove(&(root.clone(), folder.clone()));
                notes.folders.insert((root, folder), entries);
            }
            NotesUpdate::SetRecent(recent) => {
                notes.recent = recent.into_iter().map(|(note, _)| note).collect();
            }
            NotesUpdate::SetEntities(entities) => notes.entities = entities,
            NotesUpdate::Search(found) => notes.search = Some(*found),
            NotesUpdate::Entity(detail) => notes.entity = Some(*detail),
            NotesUpdate::SetTrash(trash) => {
                if std::mem::take(&mut notes.awaiting_trash) {
                    notes.last_trashed = trash.first().map(|entry| entry.id.clone());
                }
                notes.trash = trash;
            }
            NotesUpdate::TextcatOffer { roots } => notes.offer = Some(roots),
            NotesUpdate::Failed { message } => notes.failure = Some(message),
            NotesUpdate::Sync(sync) => {
                notes.sync.insert(sync.root.clone(), sync);
            }
            other => self.note_update(other),
        }
        self.ask_missing_folders();
        self.request_redraw();
    }

    /// What the service said about the note open.
    fn note_update(&mut self, update: NotesUpdate) {
        let notes = &mut self.shell.notes;
        match update {
            NotesUpdate::Opened(view) => notes.opened(*view),
            NotesUpdate::Created(note) => {
                self.notes_request(NotesRequest::OpenNote(note));
            }
            NotesUpdate::Moved { from, to } => notes.moved(&from, &to),
            NotesUpdate::Removed(note) => notes.removed(&note),
            NotesUpdate::Changed { note, edits, .. } => notes.changed(&note, &edits),
            NotesUpdate::Saved(note) => notes.mark(&note, |open| open.saved = true),
            NotesUpdate::SaveFailed { note, message } => {
                notes.failure = Some(format!("{note} wasn't saved: {message}"));
            }
            NotesUpdate::Conflict { note, theirs } => {
                notes.mark(&note, |open| open.conflict = Some(theirs));
            }
            NotesUpdate::SetRevisions { note, revisions } => {
                let open = notes.note.as_ref().is_some_and(|o| o.view.note == note);
                if open {
                    notes.side.revisions = revisions;
                }
            }
            NotesUpdate::EditSwitch { note, on } => {
                notes.mark(&note, |open| open.view.edit_switch = on);
            }
            NotesUpdate::ChatStarted { note, agent } => {
                let shown = notes
                    .note
                    .as_ref()
                    .is_some_and(|open| open.view.note == note);
                notes.mark(&note, |open| open.view.chats.push(agent.clone()));
                if shown && notes.side.awaiting {
                    self.show_chat(agent);
                }
            }
            _ => {}
        }
    }
}

impl NotesState {
    fn set_roots(&mut self, roots: Vec<RootView>) {
        let ids: HashSet<&RootId> = roots.iter().map(|root| &root.id).collect();
        self.folders.retain(|(root, _), _| ids.contains(root));
        self.roots = roots;
    }

    fn opened(&mut self, view: OpenedNoteView) {
        self.side.revisions.clear();
        let text = match &view.body {
            FileBody::Text { text } => text.clone(),
            FileBody::Binary { byte_len } => format!("(a binary file of {byte_len} bytes)"),
        };
        let mode = self.settings.editor.markdown_mode;
        let mut editor = zui::kit::TextAreaState::with_text(text.as_str());
        editor
            .interaction
            .handle(&zui::Event::Focus(true), zui::geom::Rect::default());
        self.note = Some(OpenNote {
            decorations: editor::opened_decorations(&text, mode),
            editor,
            view,
            saved: true,
            conflict: None,
            removed: false,
        });
        self.entity = None;
    }

    fn mark(&mut self, note: &NoteRef, change: impl FnOnce(&mut OpenNote)) {
        if let Some(open) = self.note.as_mut().filter(|open| &open.view.note == note) {
            change(open);
        }
    }

    fn moved(&mut self, from: &NoteRef, to: &NoteRef) {
        let inside = |note: &NoteRef| note.root == from.root && note.path.starts_with(&from.path);
        if let Some(open) = self.note.as_mut().filter(|open| inside(&open.view.note)) {
            let rest = &open.view.note.path.as_str()[from.path.as_str().len()..];
            if let Ok(path) = NotePath::new(&format!("{}{rest}", to.path)) {
                open.view.note = NoteRef::new(to.root.clone(), path);
            }
        }
        self.forget_folders_of(from);
        self.forget_folders_of(to);
    }

    fn removed(&mut self, note: &NoteRef) {
        self.mark(note, |open| open.removed = true);
        self.forget_folders_of(note);
    }

    /// The folder holding `note` will be read again.
    fn forget_folders_of(&mut self, note: &NoteRef) {
        self.folders
            .remove(&(note.root.clone(), note.path.parent()));
    }

    fn changed(&mut self, note: &NoteRef, edits: &[aura_core_notes::TextEdit]) {
        let mode = self.settings.editor.markdown_mode;
        self.mark(note, |open| {
            open.changed(edits, mode);
            open.conflict = None;
        });
    }

    /// Whether `root` is shown open.
    pub(crate) fn root_open(&self, root: &RootId) -> bool {
        !self.closed_roots.contains(root)
    }
}
