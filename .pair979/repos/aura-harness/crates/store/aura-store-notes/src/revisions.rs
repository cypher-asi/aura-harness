//! Revisions: copies of a note taken before every sidekick edit, before
//! a restore or an outside change replaces the editor's text, and at
//! most every [`REVISION_INTERVAL`] while typing. The text goes into the
//! content-addressed snapshot store (zstd, deduplicated); each note's
//! list of revisions is a small JSON index beside it, newest last, cut
//! to the newest [`REVISIONS_KEPT`].
//!
//! Notes stay files; revisions are Aura's own and live in
//! `AURA_HOME/notes/revisions`. A blob no index names any more stays
//! until a later sweep; it is compressed and shared by every note with
//! the same text.

use crate::atomic::write_atomic;
use crate::error::{io, NotesStoreError, Result};
use aura_core_notes::limits::{REVISIONS_KEPT, REVISION_INTERVAL};
pub use aura_core_notes::listing::{Revision, RevisionReason};
use aura_core_notes::NoteRef;
use aura_store_snapshot::{FsSnapshotStore, SnapshotStore};
use serde::{Deserialize, Serialize};
use std::path::PathBuf;

#[derive(Debug, Default, Serialize, Deserialize)]
struct Index {
    note: Option<NoteRef>,
    revisions: Vec<Revision>,
}

/// Every note's revisions.
#[derive(Debug)]
pub struct Revisions {
    blobs: FsSnapshotStore,
    index_dir: PathBuf,
}

impl Revisions {
    /// The revisions under `dir`, made if missing.
    ///
    /// # Errors
    /// IO failures.
    pub fn open(dir: impl Into<PathBuf>) -> Result<Self> {
        let dir = dir.into();
        let index_dir = dir.join("index");
        std::fs::create_dir_all(&index_dir).map_err(io("creating revisions", &index_dir))?;
        Ok(Self {
            blobs: FsSnapshotStore::open(dir.join("blobs"))?,
            index_dir,
        })
    }

    /// Keep a copy of `note` holding `text`, taken at `now_ms`. A text the
    /// newest revision holds already isn't kept twice. Returns the newest
    /// revision.
    ///
    /// # Errors
    /// IO and snapshot failures.
    pub fn take(
        &self,
        note: &NoteRef,
        text: &str,
        reason: RevisionReason,
        now_ms: u64,
    ) -> Result<Revision> {
        let mut index = self.read(note)?;
        let hash = blake3::hash(text.as_bytes()).to_hex().to_string();
        if let Some(newest) = index.revisions.last() {
            if newest.hash == hash {
                return Ok(newest.clone());
            }
        }
        self.blobs.put_bytes(text.as_bytes())?;
        let revision = Revision {
            at_ms: now_ms.max(index.revisions.last().map_or(0, |r| r.at_ms + 1)),
            hash,
            byte_len: text.len() as u64,
            reason,
        };
        index.revisions.push(revision.clone());
        let excess = index.revisions.len().saturating_sub(REVISIONS_KEPT);
        index.revisions.drain(..excess);
        index.note = Some(note.clone());
        self.write(note, &index)?;
        Ok(revision)
    }

    /// Whether a typing revision is due for `note` at `now_ms`: none was
    /// taken in the last [`REVISION_INTERVAL`].
    ///
    /// # Errors
    /// IO failures reading its index.
    pub fn typing_due(&self, note: &NoteRef, now_ms: u64) -> Result<bool> {
        let interval = u64::try_from(REVISION_INTERVAL.as_millis()).unwrap_or(u64::MAX);
        Ok(self
            .read(note)?
            .revisions
            .last()
            .is_none_or(|newest| now_ms.saturating_sub(newest.at_ms) >= interval))
    }

    /// `note`'s revisions, newest first.
    ///
    /// # Errors
    /// IO failures reading its index.
    pub fn list(&self, note: &NoteRef) -> Result<Vec<Revision>> {
        let mut revisions = self.read(note)?.revisions;
        revisions.reverse();
        Ok(revisions)
    }

    /// The text of `note`'s revision taken at `at_ms`.
    ///
    /// # Errors
    /// [`NotesStoreError::NoRevision`], snapshot failures.
    pub fn text(&self, note: &NoteRef, at_ms: u64) -> Result<String> {
        let missing = || NotesStoreError::NoRevision(note.clone(), at_ms);
        let index = self.read(note)?;
        let revision = index
            .revisions
            .iter()
            .find(|r| r.at_ms == at_ms)
            .ok_or_else(missing)?;
        let bytes = self.blobs.get(&revision.hash)?.ok_or_else(missing)?;
        String::from_utf8(bytes.to_vec()).map_err(|_| missing())
    }

    /// `from` (a note, or a folder of notes) was renamed or moved to
    /// `to`: the revisions follow. Returns how many notes' moved.
    ///
    /// # Errors
    /// IO failures.
    pub fn rename(&self, from: &NoteRef, to: &NoteRef) -> Result<usize> {
        let mut moved = 0;
        let reader =
            std::fs::read_dir(&self.index_dir).map_err(io("listing revisions", &self.index_dir))?;
        for entry in reader.filter_map(std::result::Result::ok) {
            let Ok(bytes) = std::fs::read(entry.path()) else {
                continue;
            };
            let Ok(mut index) = serde_json::from_slice::<Index>(&bytes) else {
                continue;
            };
            let Some(note) = index.note.clone() else {
                continue;
            };
            if note.root != from.root || !note.path.starts_with(&from.path) {
                continue;
            }
            let rest = &note.path.as_str()[from.path.as_str().len()..];
            let Ok(path) = aura_core_notes::NotePath::new(&format!("{}{rest}", to.path)) else {
                continue;
            };
            let target = NoteRef::new(to.root.clone(), path);
            index.note = Some(target.clone());
            self.write(&target, &index)?;
            std::fs::remove_file(entry.path()).map_err(io("moving revisions", entry.path()))?;
            moved += 1;
        }
        Ok(moved)
    }

    fn index_path(&self, note: &NoteRef) -> PathBuf {
        let name = blake3::hash(note.to_string().as_bytes()).to_hex();
        self.index_dir.join(format!("{}.json", &name[..32]))
    }

    fn read(&self, note: &NoteRef) -> Result<Index> {
        let path = self.index_path(note);
        match std::fs::read(&path) {
            Ok(bytes) => serde_json::from_slice(&bytes).map_err(|source| NotesStoreError::Json {
                context: "reading a revision index",
                source,
            }),
            Err(err) if err.kind() == std::io::ErrorKind::NotFound => Ok(Index::default()),
            Err(err) => Err(io("reading revisions", &path)(err)),
        }
    }

    fn write(&self, note: &NoteRef, index: &Index) -> Result<()> {
        let json = serde_json::to_vec(index).map_err(|source| NotesStoreError::Json {
            context: "writing a revision index",
            source,
        })?;
        write_atomic(&self.index_path(note), &json)
    }
}
