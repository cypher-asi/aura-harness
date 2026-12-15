//! What Notes keeps in the shared agent-state `RocksDB`: the fields the
//! user writes about a person, topic, agent or file in Details
//! (`note_entities`), and the chats imported from textcat
//! (`note_chat_archive`). The notes themselves are files
//! (`aura-store-notes`); everything else about them (mentions, backlinks)
//! is rebuilt from the files. See `docs/notes.md`.
//!
//! # Key formats
//!
//! * `note_entities`: `e/{kind}/{canonical}`, a JSON
//!   [`EntityRecord`]. The kind is `person`, `agent`, `topic` or `file`,
//!   so the first `/` after it ends it, whatever the label holds.
//! * `note_chat_archive`: `c/{root}:{path}\0{chat_id}`, a JSON
//!   [`ArchivedChat`]; and `i/{chat_id}`, that row's key. A note path
//!   and a chat id hold no NUL, so the NUL ends the note.
//!
//! Values are sealed at rest in sealed mode; keys hold labels and note
//! paths, as `channels` holds slugs.
//!
//! # Invariants
//!
//! * A chat row and its id row change in one `WriteBatch`, so an id row
//!   always names a stored chat.
//! * Moving a note's chats ([`NoteChatArchive::move_note`]) rewrites every
//!   row of it in one batch.
//! * A value that fails to unseal or decode fails the read (fail closed).
//!
//! Every method is synchronous and blocking; async callers run them on
//! `spawn_blocking`.

mod chats;
mod codec;
mod entities;

#[cfg(test)]
mod tests;

pub use aura_core_notes::chats::{ArchivedChat, ArchivedTurn, ChatRole};
pub use aura_core_notes::{EntityKey, EntityKind, EntityRecord};
pub use chats::NoteChatArchive;
pub use entities::NoteEntityStore;

use crate::seal::SealError;

/// Why a Notes store call failed.
#[derive(Debug, thiserror::Error)]
#[non_exhaustive]
pub enum NotesDbError {
    /// The database was opened without the family.
    #[error("missing column family {0}")]
    MissingColumnFamily(&'static str),
    /// `RocksDB` failed.
    #[error("{context}: {source}")]
    Rocks {
        /// What was being done
        context: &'static str,
        /// What failed
        #[source]
        source: rocksdb::Error,
    },
    /// A value could not be encoded or decoded.
    #[error("{context}: {source}")]
    Serde {
        /// What was being done
        context: &'static str,
        /// What failed
        #[source]
        source: serde_json::Error,
    },
    /// A value could not be sealed or opened.
    #[error("{context}: {source}")]
    Seal {
        /// What was being done
        context: &'static str,
        /// What failed
        #[source]
        source: SealError,
    },
    /// A chat id that can't key a row.
    #[error("not a chat id: {0:?}")]
    InvalidChatId(String),
}
