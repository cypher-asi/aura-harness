//! Opening, saving, creating, renaming and moving notes and folders.
//! Every call is blocking; async callers run them on `spawn_blocking`.

use crate::atomic::write_atomic;
use crate::error::{io, NotesStoreError, Result};
use crate::roots::{Root, Roots};
use aura_core_notes::limits::OPEN_LIMIT_BYTES;
use aura_core_notes::naming::{
    free_name, is_dated_name, name_from_first_line, new_note_name, NoteDate,
};
use aura_core_notes::{FileBody, FileMeta, NotePath, NoteRef, RootId};
use serde::{Deserialize, Serialize};
use std::path::Path;
use std::time::UNIX_EPOCH;

/// A note as opened.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct OpenedNote {
    /// Which note
    pub note: NoteRef,
    /// Its meta
    pub meta: FileMeta,
    /// Its text (with `\n` endings) or, for a binary file, its size
    pub body: FileBody,
    /// The hash of its bytes on disk ([`digest`])
    pub digest: String,
    /// When it last changed on disk, in ms since the epoch
    pub modified_ms: u64,
}

/// The hash Notes keys a file's content by: blake3, hex.
#[must_use]
pub fn digest(bytes: &[u8]) -> String {
    blake3::hash(bytes).to_hex().to_string()
}

/// Open `note`.
///
/// # Errors
/// Not found, too large, a path leaving its root, IO failures.
pub fn open(roots: &Roots, note: &NoteRef) -> Result<OpenedNote> {
    let file = roots.resolve(note)?;
    let info = std::fs::metadata(&file).map_err(|err| not_found(err, &note.path, &file))?;
    if info.is_dir() {
        return Err(NotesStoreError::NotFound(note.path.clone()));
    }
    if info.len() > OPEN_LIMIT_BYTES {
        return Err(NotesStoreError::TooLarge {
            path: note.path.clone(),
            bytes: info.len(),
            limit: OPEN_LIMIT_BYTES,
        });
    }
    let bytes = std::fs::read(&file).map_err(io("reading", &file))?;
    let meta = FileMeta::of(note.path.clone(), &bytes, !info.permissions().readonly());
    Ok(OpenedNote {
        body: FileBody::of(&meta, &bytes),
        digest: digest(&bytes),
        modified_ms: modified_ms(&info),
        note: note.clone(),
        meta,
    })
}

/// Write the editor's `text` (with `\n` endings) to `note`, in the line
/// endings and final newline `meta` gives. Returns the hash of what was
/// written, for the watcher's own-write filter.
///
/// # Errors
/// [`NotesStoreError::ReadOnly`], a path leaving its root, IO failures.
pub fn save(roots: &Roots, note: &NoteRef, meta: &FileMeta, text: &str) -> Result<String> {
    if meta.read_only {
        return Err(NotesStoreError::ReadOnly(note.path.clone()));
    }
    let file = roots.resolve(note)?;
    let trailing = meta.trailing_newline || (meta.byte_len == 0 && text.ends_with('\n'));
    let bytes = meta.line_ending.restore(text, trailing).into_bytes();
    write_atomic(&file, &bytes)?;
    Ok(digest(&bytes))
}

/// A new, empty note in `folder` of `root` (its top when `None`), named
/// after `date`.
///
/// # Errors
/// An unknown root or folder, IO failures.
pub fn create_note(
    roots: &Roots,
    root: &RootId,
    folder: Option<&NotePath>,
    date: NoteDate,
) -> Result<NoteRef> {
    let root = roots.get(root)?;
    let dir = folder_dir(root, folder)?;
    let name = new_note_name(date, |name| dir.join(name).exists());
    let path = child(folder, &name)?;
    let file = root.resolve(&path)?;
    create_empty(&file, &path)?;
    Ok(NoteRef::new(root.id.clone(), path))
}

/// A new, empty note named `name` in `folder` of `root`; `.md` is added
/// to a name with no extension, and a taken name gets a number.
///
/// # Errors
/// A bad name, an unknown root or folder, IO failures.
pub fn create_named(
    roots: &Roots,
    root: &RootId,
    folder: Option<&NotePath>,
    name: &str,
) -> Result<NoteRef> {
    let root = roots.get(root)?;
    let dir = folder_dir(root, folder)?;
    let wanted = child(folder, name.trim())?;
    let (stem, ext) = match wanted.extension() {
        Some(ext) => (wanted.stem().to_owned(), ext),
        None => (wanted.file_name().to_owned(), "md".to_owned()),
    };
    let name = free_name(&stem, &ext, |name| dir.join(name).exists());
    let path = child(folder, &name)?;
    create_empty(&root.resolve(&path)?, &path)?;
    Ok(NoteRef::new(root.id.clone(), path))
}

/// A new folder `name` in `parent` of `root`.
///
/// # Errors
/// [`NotesStoreError::Exists`], a bad name, IO failures.
pub fn create_folder(
    roots: &Roots,
    root: &RootId,
    parent: Option<&NotePath>,
    name: &str,
) -> Result<NotePath> {
    let root = roots.get(root)?;
    let path = child(parent, name)?;
    let dir = root.resolve(&path)?;
    if dir.exists() {
        return Err(NotesStoreError::Exists(path));
    }
    std::fs::create_dir(&dir).map_err(io("creating folder", &dir))?;
    Ok(path)
}

/// Give `note` (a file or folder) the name `name` in the same folder.
///
/// # Errors
/// [`NotesStoreError::Exists`], a bad name, not found, IO failures.
pub fn rename(roots: &Roots, note: &NoteRef, name: &str) -> Result<NoteRef> {
    let to = NoteRef::new(note.root.clone(), note.path.with_file_name(name)?);
    relocate(roots, note, &to)
}

/// Move `note` into `folder` of root `to_root` (its top when `None`),
/// keeping its name.
///
/// # Errors
/// [`NotesStoreError::Exists`], a folder moved into itself, not found,
/// IO failures.
pub fn move_to(
    roots: &Roots,
    note: &NoteRef,
    to_root: &RootId,
    folder: Option<&NotePath>,
) -> Result<NoteRef> {
    let to = NoteRef::new(to_root.clone(), child(folder, note.path.file_name())?);
    if to.root == note.root && to.path.starts_with(&note.path) && to.path != note.path {
        return Err(NotesStoreError::Exists(to.path));
    }
    relocate(roots, note, &to)
}

/// textcat's one rename: a note still under its dated name takes the
/// name of its first line with words. Returns where it went, or `None`
/// when it keeps its name.
///
/// # Errors
/// IO failures.
pub fn rename_from_first_line(
    roots: &Roots,
    note: &NoteRef,
    text: &str,
) -> Result<Option<NoteRef>> {
    if !is_dated_name(note.path.file_name()) {
        return Ok(None);
    }
    let Some(wanted) = name_from_first_line(text) else {
        return Ok(None);
    };
    let root = roots.get(&note.root)?;
    let dir = folder_dir(root, note.path.parent().as_ref())?;
    let stem = wanted.strip_suffix(".md").unwrap_or(&wanted);
    let name = free_name(stem, "md", |name| dir.join(name).exists());
    rename(roots, note, &name).map(Some)
}

/// Take away the empty folder `path` of `root`.
///
/// # Errors
/// [`NotesStoreError::NotEmpty`], not found, IO failures.
pub fn remove_empty_folder(roots: &Roots, root: &RootId, path: &NotePath) -> Result<()> {
    let dir = roots.get(root)?.resolve(path)?;
    let mut entries = std::fs::read_dir(&dir).map_err(|err| not_found(err, path, &dir))?;
    if entries.next().is_some() {
        return Err(NotesStoreError::NotEmpty(path.clone()));
    }
    std::fs::remove_dir(&dir).map_err(io("removing folder", &dir))
}

fn relocate(roots: &Roots, from: &NoteRef, to: &NoteRef) -> Result<NoteRef> {
    let source = roots.resolve(from)?;
    let target = roots.resolve(to)?;
    if !source.exists() {
        return Err(NotesStoreError::NotFound(from.path.clone()));
    }
    // On a case-insensitive file system `a.md` to `A.md` finds itself.
    let same_file = target.exists() && target.canonicalize().ok() == source.canonicalize().ok();
    if target.exists() && !same_file {
        return Err(NotesStoreError::Exists(to.path.clone()));
    }
    std::fs::rename(&source, &target).map_err(io("moving", &source))?;
    Ok(to.clone())
}

fn folder_dir(root: &Root, folder: Option<&NotePath>) -> Result<std::path::PathBuf> {
    let dir = match folder {
        Some(folder) => root.resolve(folder)?,
        None => root.dir.clone(),
    };
    if !dir.is_dir() {
        let missing = folder
            .cloned()
            .map_or_else(|| NotePath::new(&root.name), Ok)?;
        return Err(NotesStoreError::NotFound(missing));
    }
    Ok(dir)
}

fn child(folder: Option<&NotePath>, name: &str) -> Result<NotePath> {
    Ok(match folder {
        Some(folder) => folder.join(name)?,
        None => NotePath::top(name)?,
    })
}

fn create_empty(file: &Path, path: &NotePath) -> Result<()> {
    match std::fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(file)
    {
        Ok(_) => Ok(()),
        Err(err) if err.kind() == std::io::ErrorKind::AlreadyExists => {
            Err(NotesStoreError::Exists(path.clone()))
        }
        Err(err) => Err(io("creating", file)(err)),
    }
}

fn not_found(err: std::io::Error, path: &NotePath, file: &Path) -> NotesStoreError {
    if err.kind() == std::io::ErrorKind::NotFound {
        NotesStoreError::NotFound(path.clone())
    } else {
        io("reading", file)(err)
    }
}

/// When a file last changed, in ms since the epoch; 0 when unknown.
pub(crate) fn modified_ms(info: &std::fs::Metadata) -> u64 {
    info.modified()
        .ok()
        .and_then(|at| at.duration_since(UNIX_EPOCH).ok())
        .map_or(0, |since| {
            u64::try_from(since.as_millis()).unwrap_or(u64::MAX)
        })
}
