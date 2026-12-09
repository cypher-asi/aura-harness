//! Managing notes and folders: create, rename, move, trash, restore,
//! purge, and what follows a note that moved.

use super::service::{now_ms, Service};
use aura_core_notes::naming::NoteDate;
use aura_core_notes::{NotePath, NoteRef, RootId};
use aura_store_notes::files::{
    create_folder, create_named, create_note, move_to, remove_empty_folder, rename,
};
use aura_ui::events::{NotesRequest, NotesUpdate};
use chrono::Datelike;

impl Service {
    /// The requests that change what is in the roots.
    pub(super) fn manage(&mut self, request: NotesRequest) -> Result<(), String> {
        match request {
            NotesRequest::Create { root, folder, name } => {
                self.create(&root, folder.as_ref(), name)
            }
            NotesRequest::CreateFolder { root, parent, name } => {
                create_folder(&self.roots, &root, parent.as_ref(), &name)
                    .map_err(|e| e.to_string())?;
                self.list_folder(&root, parent.as_ref())
            }
            NotesRequest::Rename { note, name } => {
                self.settle(&note);
                let to = rename(&self.roots, &note, &name).map_err(|e| e.to_string())?;
                self.moved(&note, &to);
                Ok(())
            }
            NotesRequest::Move { note, root, folder } => {
                self.settle(&note);
                let to = move_to(&self.roots, &note, &root, folder.as_ref())
                    .map_err(|e| e.to_string())?;
                self.moved(&note, &to);
                Ok(())
            }
            NotesRequest::Trash(note) => self.trash_note(&note),
            NotesRequest::ListTrash => self.send_trash(),
            NotesRequest::Restore(id) => self.restore(&id),
            NotesRequest::Purge(id) => {
                self.trash_bin()?.purge(&id).map_err(|e| e.to_string())?;
                self.send_trash()
            }
            NotesRequest::RemoveFolder(folder) => {
                remove_empty_folder(&self.roots, &folder.root, &folder.path)
                    .map_err(|e| e.to_string())?;
                self.list_folder(&folder.root, folder.path.parent().as_ref())
            }
            other => Err(format!("not a notes request here: {other:?}")),
        }
    }

    fn create(
        &mut self,
        root: &RootId,
        folder: Option<&NotePath>,
        name: Option<String>,
    ) -> Result<(), String> {
        let note = match name.filter(|n| !n.trim().is_empty()) {
            Some(name) => create_named(&self.roots, root, folder, &name),
            None => create_note(&self.roots, root, folder, today()),
        }
        .map_err(|e| e.to_string())?;
        self.send(NotesUpdate::Created(note.clone()));
        self.list_folder(root, folder)?;
        self.open_note(&note)
    }

    /// Write what is unsaved of `note` (or the notes in it) before it
    /// moves, so nothing is written to where it was.
    fn settle(&mut self, note: &NoteRef) {
        let inside: Vec<NoteRef> = self
            .open
            .keys()
            .filter(|open| open.root == note.root && open.path.starts_with(&note.path))
            .cloned()
            .collect();
        for open in inside {
            let due = self
                .open
                .get_mut(&open)
                .and_then(|live| live.write_due(std::time::Instant::now(), true));
            if let Some(text) = due {
                self.write(&open, &text);
            }
        }
    }

    /// `from` (a note or folder) is now `to`: open notes, the index,
    /// revisions, imported chats and edit switches follow, and the UI is
    /// told.
    pub(super) fn moved(&mut self, from: &NoteRef, to: &NoteRef) {
        let inside: Vec<NoteRef> = self
            .open
            .keys()
            .filter(|open| open.root == from.root && open.path.starts_with(&from.path))
            .cloned()
            .collect();
        for old in inside {
            let rest = &old.path.as_str()[from.path.as_str().len()..];
            let Ok(path) = NotePath::new(&format!("{}{rest}", to.path)) else {
                continue;
            };
            if let Some(mut live) = self.open.remove(&old) {
                live.note = NoteRef::new(to.root.clone(), path);
                live.meta.path = live.note.path.clone();
                live.meta.name = live.note.path.file_name().to_owned();
                self.own.forget(&old);
                self.open.insert(live.note.clone(), live);
            }
        }
        self.index.rename(from, to);
        if let Some(revisions) = &self.revisions {
            let _ = revisions
                .rename(from, to)
                .map_err(super::service::log("moving revisions"));
        }
        if let Some(db) = &self.db {
            let _ = db
                .chats
                .move_note(from, to)
                .map_err(super::service::log("moving chats"));
        }
        self.config.moved(from, to);
        let _ = self
            .config
            .save(&self.paths.dir)
            .map_err(super::service::log("saving notes config"));
        self.send(NotesUpdate::Moved {
            from: from.clone(),
            to: to.clone(),
        });
    }

    fn trash_bin(&self) -> Result<&aura_store_notes::trash::Trash, String> {
        self.trash
            .as_ref()
            .ok_or_else(|| "the trash isn't available".to_owned())
    }

    fn trash_note(&mut self, note: &NoteRef) -> Result<(), String> {
        self.settle(note);
        self.trash_bin()?
            .trash(&self.roots, note, now_ms())
            .map_err(|e| e.to_string())?;
        self.open
            .retain(|open, _| open.root != note.root || !open.path.starts_with(&note.path));
        self.index.remove(note);
        self.send(NotesUpdate::Removed(note.clone()));
        self.list_folder(&note.root, note.path.parent().as_ref())?;
        self.send_trash()
    }

    fn send_trash(&self) -> Result<(), String> {
        let entries = self.trash_bin()?.list().map_err(|e| e.to_string())?;
        self.send(NotesUpdate::SetTrash(entries));
        Ok(())
    }

    fn restore(&mut self, id: &str) -> Result<(), String> {
        let to = self
            .trash_bin()?
            .restore(&self.roots, id)
            .map_err(|e| e.to_string())?;
        self.indexed = false;
        self.list_folder(&to.root, to.path.parent().as_ref())?;
        self.send(NotesUpdate::Created(to));
        self.send_trash()
    }
}

/// Today, by the computer's clock and time zone.
fn today() -> NoteDate {
    let now = chrono::Local::now().date_naive();
    NoteDate {
        year: now.year(),
        month: u8::try_from(now.month()).unwrap_or(1),
        day: u8::try_from(now.day()).unwrap_or(1),
    }
}
