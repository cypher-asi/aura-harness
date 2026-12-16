//! What the Notes list, Details and Recently deleted show, as data the
//! stores produce and the UI draws: a folder's entries, a content search
//! hit, a trash entry, an entity's summary and backlinks, a revision.

use crate::entities::EntityKey;
use crate::file::FileKind;
use crate::path::{NotePath, NoteRef};
use crate::search::LineHit;
use serde::{Deserialize, Serialize};
use std::ops::Range;

/// A file or folder in a folder.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct TreeEntry {
    /// Where it is in its root
    pub path: NotePath,
    /// Whether it is a folder
    pub folder: bool,
    /// For a file, its kind by name (binary is only known once opened)
    pub kind: Option<FileKind>,
    /// When it last changed, in ms since the epoch
    pub modified_ms: u64,
    /// Its size, for a file
    pub byte_len: u64,
}

/// A note holding a searched text, and where.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ContentHit {
    /// The note
    pub note: NoteRef,
    /// Its lines holding the text
    pub lines: Vec<LineHit>,
}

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

/// An entity and how much it is mentioned.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct EntitySummary {
    /// Its key
    pub key: EntityKey,
    /// Its label as first written
    pub label: String,
    /// Notes mentioning it
    pub notes: usize,
    /// Mentions of it
    pub mentions: usize,
}

/// A mention of an entity: Details' backlinks.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Backlink {
    /// The note holding it
    pub note: NoteRef,
    /// Its 0-based line
    pub line: u32,
    /// Its bytes in the note
    pub range: Range<usize>,
}

/// Why a revision was taken.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum RevisionReason {
    /// Every ten minutes or so while typing
    Typing,
    /// Before the sidekick edited the note
    SidekickEdit,
    /// Before an older revision was put back
    Restore,
    /// Before a change from outside replaced the editor's text
    OutsideChange,
}

/// One copy of a note.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Revision {
    /// When it was taken, in ms since the epoch; its id within the note
    pub at_ms: u64,
    /// The hash its text is stored under
    pub hash: String,
    /// The text's size
    pub byte_len: u64,
    /// Why it was taken
    pub reason: RevisionReason,
}
