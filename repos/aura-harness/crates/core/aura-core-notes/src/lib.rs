//! # aura-core-notes
//!
//! Layer: core
//!
//! The Notes app's data and pure logic (`docs/notes.md`). Notes are
//! plain Markdown files in folders the user picks (roots); this crate
//! knows their shape and what can be computed from their text, and does
//! no IO. Reading and writing the files is `aura-store-notes`'; serving
//! them to the UI and the sidekick is `aura-app`'s.
//!
//! Rebuilt from textcat (`textcat-types`, `-mentions`, `-autosave` and
//! the entity model of `-entities`, HEAD `a1ca4a1`, MIT) from a survey of
//! its behavior: the same limits, grammar and timings, written to this
//! repo's rules.
//!
//! - [`path`]: [`RootId`], [`NotePath`] and [`NoteRef`], checked where
//!   they come in, so a note path can never leave its root.
//! - [`file`]: what a file is ([`FileKind`], [`LineEnding`],
//!   [`FileMeta`]) and how its text round-trips byte for byte.
//! - [`naming`]: a new note's dated name and its one rename from its
//!   first line.
//! - [`mentions`]: `#topic`, `#[multi word]`, `@person`, `[[file]]` and
//!   `@x:` directives, which are recorded and never run.
//! - [`entities`]: people, topics, agents and files, keyed by kind and
//!   canonical label.
//! - [`markdown`]: the line scanner, inline spans, the outline and the
//!   ranges live preview hides.
//! - [`commands`]: list continuation, paste renumbering, task toggles and
//!   bold, italic, underline and code.
//! - [`edit_ops`]: the sidekick's `str_replace`, `replace_all` and
//!   `append`.
//! - [`merge`]: the line-based three-way merge an outside change goes
//!   through.
//! - [`autosave`]: when an edited note is written.
//! - [`search`]: ranking names and labels, and finding text in a note.
//! - [`attach`]: a note put into a sidekick's prompt, capped.
//! - [`chats`]: textcat chats imported as read-only transcripts.
//! - [`listing`]: what the list, Details and Recently deleted show.
//! - [`settings`]: the Notes area of Settings.
//!
//! # Invariants
//!
//! * Every function is pure: the same inputs give the same outputs. The
//!   autosave schedule is told the time; nothing reads a clock.
//! * Byte offsets handed out always sit on `char` boundaries of the text
//!   they were computed from.
//! * Edits ([`TextEdit`]) in one change never overlap and are sorted, so
//!   applying them is unambiguous.
#![forbid(unsafe_code)]

pub mod attach;
pub mod autosave;
pub mod chats;
pub mod commands;
pub mod edit;
pub mod edit_ops;
pub mod edit_preview;
pub mod entities;
pub mod file;
pub mod limits;
pub mod listing;
pub mod markdown;
pub mod mentions;
pub mod merge;
pub mod naming;
pub mod path;
pub mod search;
pub mod settings;

pub use edit::{apply_edits, EditRangeError, Selection, TextChange, TextEdit};
pub use entities::{canonical_label, EntityKey, EntityKind, EntityRecord};
pub use file::{FileBody, FileKind, FileMeta, LineEnding};
pub use mentions::{Directive, Mention, Sigil};
pub use path::{NotePath, NoteRef, PathError, RootId};

#[cfg(not(target_arch = "wasm32"))]
use workspace_hack as _;
