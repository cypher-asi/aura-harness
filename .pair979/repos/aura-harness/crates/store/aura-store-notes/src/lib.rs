//! # aura-store-notes
//!
//! Layer: store
//!
//! The Notes app's files (`docs/notes.md`). Notes are plain Markdown
//! files in folders the user added (roots), shared with textcat; this
//! crate reads and writes them, and keeps what Aura adds beside them.
//! Rebuilt from textcat's `textcat-fs`, `-workspace` and `-watch`.
//!
//! - [`roots`]: the roots, and resolving a [`NoteRef`] to a file that
//!   can't be outside its root, symlinks included.
//! - [`files`]: open, save (in the file's own line endings), create with
//!   a dated name, rename (and textcat's one rename from the first line),
//!   move, and folders.
//! - [`atomic`]: temp file, sync, rename.
//! - [`tree`]: the lazy folder tree, the walk, Recent and content search.
//! - [`trash`]: Aura's trash, restore, and the 30-day purge.
//! - [`watch`]: outside changes, and the own-write filter.
//! - [`index`]: the in-memory entity index and backlinks.
//! - [`revisions`]: copies of a note, kept in the snapshot store.
//! - [`sync`]: sync with textcat's cloud, opt-in per root.
//!
//! # Invariants
//!
//! * No file outside a root is read or written: every path is a checked
//!   [`aura_core_notes::NotePath`], and [`roots::Root::resolve`] refuses one
//!   that leads out through a symlink.
//! * A note on disk is always whole: writes are atomic.
//! * A text file written back keeps its line endings and final newline.
//! * Note content is never logged; logs name roots and counts.
//!
//! Every call is synchronous and blocking; async callers run them on
//! `spawn_blocking`. Only the watcher runs on a thread of its own.
//!
//! [`NoteRef`]: aura_core_notes::NoteRef
#![forbid(unsafe_code)]

pub mod atomic;
mod error;
pub mod files;
pub mod index;
pub mod revisions;
pub mod roots;
pub mod sync;
pub mod trash;
pub mod tree;
pub mod watch;

pub use error::{NotesStoreError, Result};
pub use roots::{Root, Roots};

use workspace_hack as _;
