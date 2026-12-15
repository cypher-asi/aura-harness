//! Why a Notes file operation failed.

use aura_core_notes::{NotePath, PathError, RootId};
use std::path::PathBuf;

/// Why a Notes file operation failed. Messages name the note, never its
/// content.
#[derive(Debug, thiserror::Error)]
#[non_exhaustive]
pub enum NotesStoreError {
    /// A path that isn't a valid note path.
    #[error(transparent)]
    Path(#[from] PathError),
    /// A root id that isn't one of the roots.
    #[error("no root {0}")]
    UnknownRoot(RootId),
    /// A path that resolves outside its root (through a symlink).
    #[error("{0} resolves outside its root")]
    OutsideRoot(NotePath),
    /// The note or folder isn't there.
    #[error("{0} doesn't exist")]
    NotFound(NotePath),
    /// No trash entry has this id.
    #[error("no trash entry {0}")]
    NoTrashEntry(String),
    /// The note has no revision taken at that time.
    #[error("{0} has no revision {1}")]
    NoRevision(aura_core_notes::NoteRef, u64),
    /// Something is there already.
    #[error("{0} exists already")]
    Exists(NotePath),
    /// A folder that still holds something.
    #[error("{0} isn't empty")]
    NotEmpty(NotePath),
    /// A note that can't be written: binary, or not writable on disk.
    #[error("{0} is read-only")]
    ReadOnly(NotePath),
    /// A file too big to open as text.
    #[error("{path} is {bytes} bytes, over the {limit}-byte limit")]
    TooLarge {
        /// The file
        path: NotePath,
        /// Its size
        bytes: u64,
        /// The limit
        limit: u64,
    },
    /// The file system failed.
    #[error("{context} {path}: {source}")]
    Io {
        /// What was being done
        context: &'static str,
        /// Where
        path: PathBuf,
        /// What failed
        #[source]
        source: std::io::Error,
    },
    /// A stored index couldn't be read or written.
    #[error("{context}: {source}")]
    Json {
        /// What was being done
        context: &'static str,
        /// What failed
        #[source]
        source: serde_json::Error,
    },
    /// The revision store failed.
    #[error("revisions: {0}")]
    Snapshot(#[from] aura_store_snapshot::SnapshotError),
    /// The watcher couldn't start or watch a root.
    #[error("watching {path}: {source}")]
    Watch {
        /// The root's folder
        path: PathBuf,
        /// What failed
        #[source]
        source: notify::Error,
    },
}

/// The crate's result.
pub type Result<T, E = NotesStoreError> = std::result::Result<T, E>;

/// An IO error with what was being done and where.
pub(crate) fn io(
    context: &'static str,
    path: impl Into<PathBuf>,
) -> impl FnOnce(std::io::Error) -> NotesStoreError {
    let path = path.into();
    move |source| NotesStoreError::Io {
        context,
        path,
        source,
    }
}
