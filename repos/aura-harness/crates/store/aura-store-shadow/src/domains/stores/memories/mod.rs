//! [`Memories`]: each agent's memories (`agent_memories`, #201), the store
//! section 7.1 copies after the agent settings.
//!
//! # Rows
//!
//! Each row of the family, keyed as stored and its body the opened value
//! as stored (the key formats are `aura_store_db`'s `memories` module
//! docs):
//!
//! - `agent_id (32) ++ memory_id (16)`: a memory, JSON.
//! - `agent_id (32) ++ [0xFF; 16]`: the import sources the agent has
//!   applied, JSON.
//!
//! The family is the fold of the memory transactions in each agent's
//! record, changed only in the batch that appends them, so the record's
//! copy holds the same memories; the family is what the app reads, so it
//! is copied too. A removed memory's row is deleted locally and leaves the
//! copy at the next pass. The node's memory families (`memory_*`) are
//! Phase 6's (section 5): the hub never writes them.
//!
//! # Assumptions and failure modes
//!
//! The family is read as it stands (`RocksStore::family_values`), so the
//! listing works on the secondary `aura db verify` opens. A family that
//! can't be read or a value that doesn't open fails the listing, so the
//! pass fails and nothing of the copy is deleted. Nothing here writes
//! locally.

use crate::domains::{Domain, LocalRow};
use aura_db::Table;
use aura_store_db::{cf, RocksStore};
use std::sync::Arc;
use crate::domains::{Opening, Store};

/// Each agent's memories, folded from its record.
pub const AGENT_MEMORIES: Table = Table::new(6, "memories");

/// The store, as `super::ALL` lists it.
pub const STORE: Store = Store {
    name: "memories",
    tables: &[AGENT_MEMORIES],
    open,
};


/// The memories of one local store.
pub struct Memories {
    store: Arc<RocksStore>,
}

impl Memories {
    /// The memories of `store`, as the app opens it or as a secondary.
    #[must_use]
    pub const fn new(store: Arc<RocksStore>) -> Self {
        Self { store }
    }
}

impl Domain for Memories {
    fn name(&self) -> &'static str {
        STORE.name
    }

    fn tables(&self) -> &'static [Table] {
        STORE.tables
    }

    fn rows(&self) -> Result<Vec<LocalRow>, String> {
        let family = cf::AGENT_MEMORIES;
        let values = self
            .store
            .family_values(family)
            .map_err(|e| format!("reading {family}: {e}"))?;
        Ok(values
            .into_iter()
            .map(|(key, plain)| LocalRow {
                table: AGENT_MEMORIES,
                key,
                plain,
            })
            .collect())
    }
}


fn open(at: &Opening<'_>) -> Arc<dyn Domain> {
    Arc::new(Memories::new(Arc::clone(at.store)))
}

#[cfg(test)]
mod tests;
