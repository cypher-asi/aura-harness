//! Trash: a trashed note or folder moves into Aura's own trash folder
//! with a record of where it came from, can be restored from Recently
//! deleted, and is purged after [`TRASH_KEEP`].
//!
//! Each entry is a folder `<trash>/<id>/` holding the item under its own
//! name and `entry.json`. An entry whose record can't be read is left
//! alone, never purged blind.

use crate::error::{io, NotesStoreError, Result};
use crate::roots::Roots;
use aura_core_notes::limits::TRASH_KEEP;
use aura_core_notes::naming::free_name;
use aura_core_notes::{NotePath, NoteRef};
use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};

const RECORD: &str = "entry.json";

/// A trashed note or folder.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct TrashEntry {
    /// The entry's id: its folder in the trash
    pub id: String,
    /// Where it was
    pub from: NoteRef,
    /// Whether it is a folder
    pub folder: bool,
    /// When it was trashed, in ms since the epoch
    pub trashed_ms: u64,
}

/// The trash folder.
#[derive(Debug, Clone)]
pub struct Trash {
    dir: PathBuf,
}

impl Trash {
    /// The trash in `dir` (`AURA_HOME/notes-trash`), made if missing.
    ///
    /// # Errors
    /// IO failures.
    pub fn open(dir: impl Into<PathBuf>) -> Result<Self> {
        let dir = dir.into();
        std::fs::create_dir_all(&dir).map_err(io("creating trash", &dir))?;
        Ok(Self { dir })
    }

    /// Move `note` to the trash at `now_ms`.
    ///
    /// # Errors
    /// Not found, IO failures. Moving across file systems copies and then
    /// removes.
    pub fn trash(&self, roots: &Roots, note: &NoteRef, now_ms: u64) -> Result<TrashEntry> {
        let source = roots.resolve(note)?;
        let info =
            std::fs::metadata(&source).map_err(|_| NotesStoreError::NotFound(note.path.clone()))?;
        let id = format!("{now_ms:015}-{}", short_hash(note));
        let entry = TrashEntry {
            id: id.clone(),
            from: note.clone(),
            folder: info.is_dir(),
            trashed_ms: now_ms,
        };
        let home = self.dir.join(&id);
        std::fs::create_dir_all(&home).map_err(io("creating trash entry", &home))?;
        write_record(&home, &entry)?;
        move_item(&source, &home.join(note.path.file_name()))?;
        Ok(entry)
    }

    /// Every entry, newest first.
    ///
    /// # Errors
    /// IO failures reading the trash folder.
    pub fn list(&self) -> Result<Vec<TrashEntry>> {
        let reader = std::fs::read_dir(&self.dir).map_err(io("listing trash", &self.dir))?;
        let mut entries: Vec<TrashEntry> = reader
            .filter_map(std::result::Result::ok)
            .filter_map(|e| read_record(&e.path()))
            .collect();
        entries.sort_by_key(|e| std::cmp::Reverse(e.trashed_ms));
        Ok(entries)
    }

    /// Put entry `id` back where it was, under a free name if that one is
    /// taken now. Returns where it went.
    ///
    /// # Errors
    /// Not found (the entry, or its root's folder), IO failures.
    pub fn restore(&self, roots: &Roots, id: &str) -> Result<NoteRef> {
        let home = self.entry_dir(id)?;
        let entry = read_record(&home).ok_or_else(|| not_an_entry(id))?;
        let root = roots.get(&entry.from.root)?;
        let parent = entry.from.path.parent();
        let dir = match &parent {
            Some(parent) => root.resolve(parent)?,
            None => root.dir.clone(),
        };
        std::fs::create_dir_all(&dir).map_err(io("restoring into", &dir))?;
        let original = entry.from.path.file_name();
        let name = free_in(&dir, &entry.from.path);
        let to = entry.from.path.with_file_name(&name)?;
        move_item(&home.join(original), &root.resolve(&to)?)?;
        std::fs::remove_dir_all(&home).map_err(io("clearing trash entry", &home))?;
        Ok(NoteRef::new(root.id.clone(), to))
    }

    /// Delete entry `id` for good.
    ///
    /// # Errors
    /// Not found, IO failures.
    pub fn purge(&self, id: &str) -> Result<()> {
        let home = self.entry_dir(id)?;
        std::fs::remove_dir_all(&home).map_err(io("purging", &home))
    }

    /// Delete every entry trashed more than [`TRASH_KEEP`] before
    /// `now_ms`. Returns how many went.
    ///
    /// # Errors
    /// IO failures.
    pub fn purge_expired(&self, now_ms: u64) -> Result<usize> {
        let keep = u64::try_from(TRASH_KEEP.as_millis()).unwrap_or(u64::MAX);
        let mut purged = 0;
        for entry in self.list()? {
            if now_ms.saturating_sub(entry.trashed_ms) > keep {
                self.purge(&entry.id)?;
                purged += 1;
            }
        }
        Ok(purged)
    }

    fn entry_dir(&self, id: &str) -> Result<PathBuf> {
        let fine = !id.is_empty() && id.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-');
        let home = self.dir.join(id);
        if !fine || !home.is_dir() {
            return Err(not_an_entry(id));
        }
        Ok(home)
    }
}

fn not_an_entry(id: &str) -> NotesStoreError {
    NotesStoreError::NoTrashEntry(id.to_owned())
}

/// The first of `original`, `stem 2.ext`, `stem 3.ext`, ... free in
/// `dir`; a name with no extension gets no dot.
fn free_in(dir: &Path, from: &NotePath) -> String {
    let original = from.file_name();
    if !dir.join(original).exists() {
        return original.to_owned();
    }
    match from.extension() {
        Some(ext) => free_name(from.stem(), &ext, |name| dir.join(name).exists()),
        None => (2_u32..)
            .map(|n| format!("{original} {n}"))
            .find(|name| !dir.join(name).exists())
            .unwrap_or_else(|| original.to_owned()),
    }
}

fn short_hash(note: &NoteRef) -> String {
    let hash = blake3::hash(note.to_string().as_bytes()).to_hex();
    hash[..8].to_owned()
}

fn write_record(home: &Path, entry: &TrashEntry) -> Result<()> {
    let json = serde_json::to_vec_pretty(entry).map_err(|source| NotesStoreError::Json {
        context: "writing a trash record",
        source,
    })?;
    crate::atomic::write_atomic(&home.join(RECORD), &json)
}

fn read_record(home: &Path) -> Option<TrashEntry> {
    let bytes = std::fs::read(home.join(RECORD)).ok()?;
    serde_json::from_slice(&bytes).ok()
}

fn move_item(from: &Path, to: &Path) -> Result<()> {
    if std::fs::rename(from, to).is_ok() {
        return Ok(());
    }
    copy_all(from, to)?;
    if from.is_dir() {
        std::fs::remove_dir_all(from).map_err(io("removing", from))
    } else {
        std::fs::remove_file(from).map_err(io("removing", from))
    }
}

fn copy_all(from: &Path, to: &Path) -> Result<()> {
    if !from.is_dir() {
        std::fs::copy(from, to).map_err(io("copying", from))?;
        return Ok(());
    }
    std::fs::create_dir_all(to).map_err(io("copying", to))?;
    for entry in std::fs::read_dir(from).map_err(io("copying", from))? {
        let entry = entry.map_err(io("copying", from))?;
        copy_all(&entry.path(), &to.join(entry.file_name()))?;
    }
    Ok(())
}
