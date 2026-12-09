//! [`Notes`]: what the Notes app keeps in the local store
//! (`docs/notes.md`): the fields Details holds about people, topics,
//! agents and files (`note_entities`), and the chats imported from
//! textcat (`note_chat_archive`). The notes themselves are files and are
//! not copied here; they travel through sync.
//!
//! # Rows
//!
//! * `note_entities` (43): one row per entity, keyed as stored
//!   (`e/{kind}/{canonical}`), its body the opened record, JSON.
//! * `note_chat_archive` (44): one row per chat, keyed as stored
//!   (`c/{root}:{path}\0{chat_id}`), its body the opened chat, JSON. A
//!   moved note's chats move to new keys, so the pass after a move
//!   deletes the old rows and sends the new.
//!
//! The archive's id rows (`i/{chat_id}`) are not copied: each is derived
//! from its chat row's key, and their values are never sealed, so they
//! are skipped before they are read.
//!
//! # Assumptions and failure modes
//!
//! The families are read as they stand (`RocksStore::family_values_where`),
//! so the listing works on the secondary `aura db verify` opens. A family
//! that can't be read or a row that doesn't open fails the listing, so
//! the pass fails and nothing of the copy is deleted. Nothing here writes
//! locally.

use crate::domains::{Domain, LocalRow};
use crate::domains::{Opening, Store};
use aura_db::Table;
use aura_store_db::{cf, RocksStore};
use std::sync::Arc;

/// Details' fields of each entity.
pub const NOTE_ENTITIES: Table = Table::new(43, "note_entities");
/// Each chat imported from textcat.
pub const NOTE_CHAT_ARCHIVE: Table = Table::new(44, "note_chat_archive");

/// The store, as `super::ALL` lists it.
pub const STORE: Store = Store {
    name: "notes",
    tables: &[NOTE_ENTITIES, NOTE_CHAT_ARCHIVE],
    open,
};

/// What a chat row's key starts with; every other row of the archive is
/// an id row.
const CHAT_PREFIX: &[u8] = b"c/";

fn open(at: &Opening<'_>) -> Arc<dyn Domain> {
    Arc::new(Notes::new(Arc::clone(at.store)))
}

/// The Notes rows of one local store.
pub struct Notes {
    store: Arc<RocksStore>,
}

impl Notes {
    /// The Notes rows of `store`, as the app opens it or as a secondary.
    #[must_use]
    pub const fn new(store: Arc<RocksStore>) -> Self {
        Self { store }
    }

    fn family(
        &self,
        family: &str,
        table: Table,
        keep: impl Fn(&[u8]) -> bool,
    ) -> Result<Vec<LocalRow>, String> {
        let values = self
            .store
            .family_values_where(family, keep)
            .map_err(|e| format!("reading {family}: {e}"))?;
        Ok(values
            .into_iter()
            .map(|(key, plain)| LocalRow { table, key, plain })
            .collect())
    }
}

impl Domain for Notes {
    fn name(&self) -> &'static str {
        STORE.name
    }

    fn tables(&self) -> &'static [Table] {
        STORE.tables
    }

    fn rows(&self) -> Result<Vec<LocalRow>, String> {
        let mut rows = self.family(cf::NOTE_ENTITIES, NOTE_ENTITIES, |_| true)?;
        rows.extend(
            self.family(cf::NOTE_CHAT_ARCHIVE, NOTE_CHAT_ARCHIVE, |key| {
                key.starts_with(CHAT_PREFIX)
            })?,
        );
        Ok(rows)
    }
}

#[cfg(test)]
mod tests;
