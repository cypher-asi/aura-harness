//! The index of each agent's memories, `agent_memories`: the fold of the
//! memory transactions in its record ([`aura_core_types::memory`]).
//!
//! # Key encoding
//!
//! | Key | Value |
//! |-----|-------|
//! | `agent_id (32) ++ memory_id (16)` | a [`Memory`], JSON, sealed |
//! | `agent_id (32) ++ [0xFF; 16]` | the import sources applied, JSON, sealed |
//!
//! # Invariants
//!
//! * The index changes only in the `WriteBatch` that appends the memory
//!   entries, folded under the agent's append lock after the sequence
//!   check ([`RocksStore::fold_memories_into_batch`]). So it never
//!   disagrees with the record: a commit that fails writes neither.
//! * [`aura_store_record::fold_memory_book`] folds the record from the start;
//!   the index must equal it ([`RocksStore::rebuild_memories`] repairs it
//!   when it doesn't).

use std::collections::BTreeSet;

use super::RocksStore;
use crate::cf;
use crate::error::{backend, StoreError};
use aura_core_types::memory::{Memory, MemoryBook};
use aura_core_types::{AgentId, MemoryId, RecordEntry};
use rocksdb::{Direction, IteratorMode, WriteBatch};

/// The last 16 bytes of an agent's import-sources row.
const IMPORTS_SUFFIX: [u8; 16] = [0xFF; 16];

fn memory_key(agent_id: AgentId, id: MemoryId) -> Vec<u8> {
    let mut key = Vec::with_capacity(48);
    key.extend_from_slice(agent_id.as_bytes());
    key.extend_from_slice(id.as_bytes());
    key
}

fn imports_key(agent_id: AgentId) -> Vec<u8> {
    let mut key = Vec::with_capacity(48);
    key.extend_from_slice(agent_id.as_bytes());
    key.extend_from_slice(&IMPORTS_SUFFIX);
    key
}

impl RocksStore {
    /// `agent_id`'s memories and import sources, as the index has them.
    ///
    /// # Errors
    /// When a row can't be read or opened.
    pub(super) fn indexed_memory_book(&self, agent_id: AgentId) -> Result<MemoryBook, StoreError> {
        let cf_memories = self.cf(cf::AGENT_MEMORIES)?;
        let prefix = agent_id.as_bytes();
        let mut book = MemoryBook::default();
        let rows = self
            .db
            .iterator_cf(&cf_memories, IteratorMode::From(prefix, Direction::Forward));
        for row in rows {
            let (key, value) = row.map_err(backend)?;
            if !key.starts_with(prefix) {
                break;
            }
            let value = self.open_value(&value)?;
            if key[prefix.len()..] == IMPORTS_SUFFIX {
                book.imports = serde_json::from_slice(&value)?;
            } else {
                let memory: Memory = serde_json::from_slice(&value)?;
                book.memories.insert(memory.id, memory);
            }
        }
        Ok(book)
    }

    /// Fold the memory transactions among `entries`, appended at their
    /// sequences, into `batch`'s index rows. Call it holding the agent's
    /// append lock, after the sequence check, so nothing else changes
    /// the index between the read and the commit.
    ///
    /// # Errors
    /// When the index can't be read or a row can't be sealed.
    pub(super) fn fold_memories_into_batch(
        &self,
        batch: &mut WriteBatch,
        agent_id: AgentId,
        entries: &[(u64, &RecordEntry)],
    ) -> Result<(), StoreError> {
        let payloads: Vec<_> = entries
            .iter()
            .filter_map(|(seq, entry)| Some((*seq, entry.tx.memory_payload()?)))
            .collect();
        if payloads.is_empty() {
            return Ok(());
        }
        let mut book = self.indexed_memory_book(agent_id)?;
        let mut touched = BTreeSet::new();
        let mut imported = false;
        for (seq, payload) in &payloads {
            let applied = book.apply(*seq, payload);
            touched.extend(applied.written);
            touched.extend(applied.removed);
            imported |= applied.imported.is_some();
        }
        self.write_book_rows(batch, agent_id, &book, &touched, imported)
    }

    /// Put `book`'s rows for `touched` (deleting those it no longer has)
    /// and, when `imports` changed, its import sources, into `batch`.
    fn write_book_rows(
        &self,
        batch: &mut WriteBatch,
        agent_id: AgentId,
        book: &MemoryBook,
        touched: &BTreeSet<MemoryId>,
        imports: bool,
    ) -> Result<(), StoreError> {
        let cf_memories = self.cf(cf::AGENT_MEMORIES)?;
        for id in touched {
            let key = memory_key(agent_id, *id);
            match book.memories.get(id) {
                Some(memory) => {
                    let value = self.seal_value(serde_json::to_vec(memory)?)?;
                    batch.put_cf(&cf_memories, key, value);
                }
                None => batch.delete_cf(&cf_memories, key),
            }
        }
        if imports {
            let value = self.seal_value(serde_json::to_vec(&book.imports)?)?;
            batch.put_cf(&cf_memories, imports_key(agent_id), value);
        }
        Ok(())
    }

    /// Rebuild `agent_id`'s index from its record, replacing what it held.
    /// Returns the memories it holds now.
    ///
    /// # Errors
    /// When the record can't be scanned or the index written.
    pub fn rebuild_memories(&self, agent_id: AgentId) -> Result<MemoryBook, StoreError> {
        let _append_guard = self.append_lock(agent_id);
        let book = aura_store_record::fold_memory_book(self, agent_id)?;
        let old = self.indexed_memory_book(agent_id)?;
        let mut batch = WriteBatch::default();
        let cf_memories = self.cf(cf::AGENT_MEMORIES)?;
        for id in old.memories.keys() {
            batch.delete_cf(&cf_memories, memory_key(agent_id, *id));
        }
        let all: BTreeSet<MemoryId> = book.memories.keys().copied().collect();
        self.write_book_rows(&mut batch, agent_id, &book, &all, true)?;
        self.db
            .write_opt(batch, &self.write_opts())
            .map_err(backend)?;
        Ok(book)
    }
}

#[cfg(test)]
mod tests;
