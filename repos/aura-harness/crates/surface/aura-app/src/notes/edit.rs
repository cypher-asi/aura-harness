//! Editing: opening a note, the editor's edits, closing, revisions,
//! changes on disk and conflicts, and textcat's one rename from the
//! first line.

use super::live::{DiskOutcome, LiveNote};
use super::service::Service;
use aura_core_notes::merge::text_edits;
use aura_core_notes::{FileBody, LineEnding, NoteRef, TextEdit};
use aura_store_notes::files::{open, rename_from_first_line};
use aura_store_notes::revisions::RevisionReason;
use aura_store_notes::watch::{ChangeKind, FileChange};
use aura_ui::events::{ChangeSource, NotesUpdate, OpenedNoteView};
use std::time::Instant;

impl Service {
    pub(super) fn open_note(&mut self, note: &NoteRef) -> Result<(), String> {
        let opened = match self.open.get(note) {
            Some(live) => (
                live.meta.clone(),
                FileBody::Text {
                    text: live.text.clone(),
                },
            ),
            None => {
                let opened = open(&self.roots, note).map_err(|e| e.to_string())?;
                if let FileBody::Text { text } = &opened.body {
                    let live = LiveNote::new(note.clone(), opened.meta.clone(), text.clone());
                    self.open.insert(note.clone(), live);
                }
                (opened.meta, opened.body)
            }
        };
        let archived_chats = match &self.db {
            Some(db) => db.chats.for_note(note).map_err(|e| e.to_string())?,
            None => Vec::new(),
        };
        let view = OpenedNoteView {
            note: note.clone(),
            meta: opened.0,
            body: opened.1,
            edit_switch: self.may_edit(note),
            chats: self.ties.chats_of(note),
            archived_chats,
        };
        self.send(NotesUpdate::Opened(Box::new(view)));
        Ok(())
    }

    pub(super) fn edited(&mut self, note: &NoteRef, edits: &[TextEdit]) -> Result<(), String> {
        let live = self
            .open
            .get_mut(note)
            .ok_or_else(|| format!("{note} isn't open"))?;
        live.edited(edits, Instant::now())
            .map_err(|e| e.to_string())
    }

    /// The editor let `note` go: save it and forget its live text.
    pub(super) fn close(&mut self, note: &NoteRef) {
        let unsaved = self
            .open
            .get_mut(note)
            .and_then(|live| live.write_due(Instant::now(), true));
        if let Some(text) = unsaved {
            self.write(note, &text);
        }
        let held = self.open.get(note).is_some_and(|live| live.save.is_dirty());
        if !held {
            self.open.remove(note);
        }
    }

    pub(super) fn list_revisions(&self, note: NoteRef) -> Result<(), String> {
        let revisions = self
            .revisions
            .as_ref()
            .ok_or("revisions aren't available")?;
        let list = revisions.list(&note).map_err(|e| e.to_string())?;
        self.send(NotesUpdate::SetRevisions {
            note,
            revisions: list,
        });
        Ok(())
    }

    pub(super) fn restore_revision(&mut self, note: &NoteRef, at_ms: u64) -> Result<(), String> {
        let revisions = self
            .revisions
            .as_ref()
            .ok_or("revisions aren't available")?;
        let old = revisions.text(note, at_ms).map_err(|e| e.to_string())?;
        if !self.open.contains_key(note) {
            self.open_note(note)?;
        }
        let current = self
            .open
            .get(note)
            .map(|live| live.text.clone())
            .ok_or_else(|| format!("{note} can't be edited"))?;
        self.revision(note, &current, RevisionReason::Restore);
        let edits = text_edits(&current, &old);
        self.change_live(note, edits, ChangeSource::Revision)
    }

    /// Change `note`'s live text by `edits` and tell the editor.
    pub(super) fn change_live(
        &mut self,
        note: &NoteRef,
        edits: Vec<TextEdit>,
        by: ChangeSource,
    ) -> Result<(), String> {
        let live = self
            .open
            .get_mut(note)
            .ok_or_else(|| format!("{note} isn't open"))?;
        live.changed_here(&edits, Instant::now())
            .map_err(|e| e.to_string())?;
        self.send(NotesUpdate::Changed {
            note: note.clone(),
            edits,
            by,
        });
        Ok(())
    }

    pub(super) fn resolve(&mut self, note: &NoteRef, keep_mine: bool) -> Result<(), String> {
        let live = self
            .open
            .get_mut(note)
            .ok_or_else(|| format!("{note} isn't open"))?;
        let mine = live.text.clone();
        let edits = live.resolve(keep_mine, Instant::now());
        if !keep_mine {
            self.revision(note, &mine, RevisionReason::OutsideChange);
            self.send(NotesUpdate::Changed {
                note: note.clone(),
                edits,
                by: ChangeSource::Resolved,
            });
        }
        Ok(())
    }

    /// The watcher saw `change`.
    pub(super) fn disk(&mut self, change: &FileChange) {
        match change.kind {
            ChangeKind::Removed => {
                self.index.remove(&change.note);
                if self.open.contains_key(&change.note) {
                    self.send(NotesUpdate::Removed(change.note.clone()));
                }
            }
            ChangeKind::Changed => self.disk_changed(&change.note),
        }
    }

    fn disk_changed(&mut self, note: &NoteRef) {
        let Ok(file) = self.roots.resolve(note) else {
            return;
        };
        let Ok(bytes) = std::fs::read(&file) else {
            return;
        };
        let hash = Self::hash(&bytes);
        if self.own.is_own(note, &hash) {
            return;
        }
        let Ok(text) = std::str::from_utf8(&bytes) else {
            return;
        };
        self.index.update(note, &hash, text);
        let theirs = LineEnding::normalize(text);
        let Some(live) = self.open.get_mut(note) else {
            return;
        };
        let mine = live.text.clone();
        match live.disk_changed(theirs.clone()) {
            DiskOutcome::Same => {}
            DiskOutcome::Merged(edits) => {
                self.revision(note, &mine, RevisionReason::OutsideChange);
                let by = ChangeSource::Disk;
                let note = note.clone();
                self.send(NotesUpdate::Changed { note, edits, by });
            }
            DiskOutcome::Conflict => {
                let note = note.clone();
                self.send(NotesUpdate::Conflict { note, theirs });
            }
        }
    }

    /// After a save: a note still under its dated name takes its first
    /// line's name.
    pub(super) fn rename_from_first_line(&mut self, note: &NoteRef, text: &str) {
        match rename_from_first_line(&self.roots, note, text) {
            Ok(Some(to)) => self.moved(note, &to),
            Ok(None) => {}
            Err(error) => tracing::warn!(%error, "renaming a note from its first line failed"),
        }
    }
}
