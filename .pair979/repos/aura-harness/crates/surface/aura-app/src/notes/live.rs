//! An open note: the editor's text, the text on disk both started from,
//! the save schedule and a conflict, if there is one.

use aura_core_notes::autosave::{Autosave, Hold, Write};
use aura_core_notes::merge::{merge3, text_edits, MergeOutcome};
use aura_core_notes::{apply_edits, EditRangeError, FileMeta, NoteRef, TextEdit};
use std::time::Instant;

/// What a change on disk did to an open note.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum DiskOutcome {
    /// The file holds what the editor has: nothing to do
    Same,
    /// The editor's text took the disk's change: these edits of it
    Merged(Vec<TextEdit>),
    /// Both changed the same lines: writes are held
    Conflict,
}

/// A note open in the editor.
#[derive(Debug, Clone)]
pub(crate) struct LiveNote {
    pub(crate) note: NoteRef,
    pub(crate) meta: FileMeta,
    /// The text on disk, as both sides last agreed
    pub(crate) base: String,
    /// The editor's text
    pub(crate) text: String,
    pub(crate) save: Autosave,
    /// The disk's text while a conflict waits
    pub(crate) theirs: Option<String>,
    /// The write in flight, and the text it writes
    pub(crate) writing: Option<(Write, String)>,
}

impl LiveNote {
    /// `note` opened holding `text`.
    pub(crate) fn new(note: NoteRef, meta: FileMeta, text: String) -> Self {
        let mut save = Autosave::default();
        if meta.read_only {
            save.hold_for(Hold::ReadOnly);
        }
        Self {
            note,
            meta,
            base: text.clone(),
            text,
            save,
            theirs: None,
            writing: None,
        }
    }

    /// The editor changed the text by `edits` at `now`.
    pub(crate) fn edited(
        &mut self,
        edits: &[TextEdit],
        now: Instant,
    ) -> Result<(), EditRangeError> {
        self.text = apply_edits(&self.text, edits)?;
        self.save.edited(now);
        Ok(())
    }

    /// The session changed the text by `edits` (a sidekick edit, a
    /// revision put back): it is unsaved like any edit.
    pub(crate) fn changed_here(
        &mut self,
        edits: &[TextEdit],
        now: Instant,
    ) -> Result<(), EditRangeError> {
        self.edited(edits, now)
    }

    /// The write to start now, if one is due (or `flush`).
    pub(crate) fn write_due(&mut self, now: Instant, flush: bool) -> Option<String> {
        let write = if flush {
            self.save.flush()
        } else {
            self.save.poll(now)
        }?;
        self.writing = Some((write, self.text.clone()));
        Some(self.text.clone())
    }

    /// The write in flight ended.
    pub(crate) fn written(&mut self, ok: bool, now: Instant) {
        if let Some((write, text)) = self.writing.take() {
            if ok {
                self.base = text;
            }
            self.save.written(write, ok, now);
        }
    }

    /// The file now holds `theirs` (not this app's write).
    pub(crate) fn disk_changed(&mut self, theirs: String) -> DiskOutcome {
        if theirs == self.text {
            self.base = theirs;
            if !self.save.is_writing() {
                self.save.reset();
            }
            return DiskOutcome::Same;
        }
        match merge3(&self.base, &self.text, &theirs) {
            MergeOutcome::Clean(merged) => {
                let edits = text_edits(&self.text, &merged);
                let mine_kept = merged != theirs;
                self.text = merged;
                self.base = theirs;
                if !mine_kept {
                    self.save.reset();
                }
                DiskOutcome::Merged(edits)
            }
            MergeOutcome::Conflict(_) => {
                self.save.hold_for(Hold::Conflict);
                self.theirs = Some(theirs);
                DiskOutcome::Conflict
            }
        }
    }

    /// Settle a conflict: keep the editor's text (written next) or take
    /// the file's. Returns the edits to the editor's text.
    pub(crate) fn resolve(&mut self, keep_mine: bool, now: Instant) -> Vec<TextEdit> {
        let Some(theirs) = self.theirs.take() else {
            return Vec::new();
        };
        if keep_mine {
            self.base = theirs;
            self.save.release(now);
            return Vec::new();
        }
        let edits = text_edits(&self.text, &theirs);
        self.text = theirs.clone();
        self.base = theirs;
        self.save.reset();
        edits
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use aura_core_notes::NotePath;

    fn live(text: &str) -> LiveNote {
        let path = NotePath::new("a.md").unwrap();
        let meta = FileMeta::of(path.clone(), text.as_bytes(), true);
        let note = NoteRef::new(aura_core_notes::RootId::new("r").unwrap(), path);
        LiveNote::new(note, meta, text.to_owned())
    }

    #[test]
    fn an_outside_change_to_other_lines_merges_into_unsaved_text() {
        let mut note = live("one\ntwo\nthree\n");
        note.edited(&[TextEdit::replace(0..3, "ONE")], Instant::now())
            .unwrap();
        let DiskOutcome::Merged(edits) = note.disk_changed("one\ntwo\nTHREE\n".into()) else {
            panic!("not merged");
        };
        assert_eq!(note.text, "ONE\ntwo\nTHREE\n");
        assert_eq!(edits.len(), 1, "only the disk's line changes in the editor");
        assert!(note.save.is_dirty(), "mine is still unsaved");
    }

    #[test]
    fn a_clean_note_takes_the_disk_and_stays_clean() {
        let mut note = live("a\n");
        assert!(matches!(
            note.disk_changed("b\n".into()),
            DiskOutcome::Merged(_)
        ));
        assert_eq!(note.text, "b\n");
        assert!(!note.save.is_dirty());
    }

    #[test]
    fn a_conflict_holds_writes_until_settled_either_way() {
        for keep_mine in [true, false] {
            let mut note = live("a\n");
            note.edited(&[TextEdit::replace(0..1, "mine")], Instant::now())
                .unwrap();
            assert_eq!(note.disk_changed("theirs\n".into()), DiskOutcome::Conflict);
            assert!(note.write_due(Instant::now(), true).is_none(), "held");
            note.resolve(keep_mine, Instant::now());
            let expected = if keep_mine { "mine\n" } else { "theirs\n" };
            assert_eq!(note.text, expected);
            assert_eq!(note.write_due(Instant::now(), true).is_some(), keep_mine);
        }
    }

    #[test]
    fn read_only_notes_never_write() {
        let mut note = live("x");
        note.meta.read_only = true;
        let mut note = LiveNote::new(note.note, note.meta, note.text);
        note.edited(&[TextEdit::insert(0, "y")], Instant::now())
            .unwrap();
        assert!(note.write_due(Instant::now(), true).is_none());
    }
}
