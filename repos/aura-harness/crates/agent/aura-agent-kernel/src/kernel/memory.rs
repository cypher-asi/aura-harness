//! Recording a change to an agent's memories: one [`SystemKind::Memory`]
//! transaction appended to the agent's record, like every other kernel
//! record, and folded into the store's memory index in the same commit.
//!
//! # Invariants
//!
//! * A change is checked against the agent's memories before it is
//!   written ([`MemoryBook::check`]); one refused writes nothing.
//! * The entry takes the agent's next sequence number through
//!   [`write_system_entry`], so it is ordered with the agent's other
//!   records, and the store folds it under the same append lock.
//! * Replay needs nothing from here: the record is the memories.
//!
//! [`SystemKind::Memory`]: aura_core_types::SystemKind::Memory

use std::sync::Arc;

use aura_core_types::memory::{Memory, MemoryAuthor, MemoryChange, MemoryPayload, MemoryRefusal};
use aura_core_types::time::now_ms;
use aura_core_types::{AgentId, Hash, Transaction, TransactionType};
use aura_store_db::Store;

use super::{write_system_entry, RecordObserver};

/// How far back a change looks for the prompt of the turn it is made in.
const TURN_LOOKBACK: usize = 200;

/// Why a memory change wasn't recorded.
#[derive(Debug, thiserror::Error)]
pub enum MemoryError {
    #[error(transparent)]
    Refused(#[from] MemoryRefusal),
    #[error(transparent)]
    Kernel(#[from] crate::KernelError),
}

/// A memory change as recorded.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MemoryRecorded {
    /// The record entry it was appended at
    pub seq: u64,
    /// The memory it changed, as it is now; `None` once removed (or for
    /// an import)
    pub memory: Option<Memory>,
}

/// What records agents' memory changes: a store and the observer told of
/// each entry. Hosts hand it to whatever offers the memory tools.
#[derive(Clone)]
pub struct MemoryWriter {
    store: Arc<dyn Store>,
    observer: Option<Arc<dyn RecordObserver>>,
}

impl MemoryWriter {
    /// A writer over `store`, telling `observer` of each entry it records.
    #[must_use]
    pub fn new(store: Arc<dyn Store>, observer: Option<Arc<dyn RecordObserver>>) -> Self {
        Self { store, observer }
    }

    /// Record `change` to `agent`'s memories, made by `by`.
    ///
    /// # Errors
    /// As [`record_memory`].
    pub fn record(
        &self,
        agent: AgentId,
        change: MemoryChange,
        by: MemoryAuthor,
    ) -> Result<MemoryRecorded, MemoryError> {
        record_memory(&self.store, agent, change, by, self.observer.as_ref())
    }

    /// The store memories are read from.
    #[must_use]
    pub fn store(&self) -> &dyn aura_store_db::ReadStore {
        self.store.as_ref()
    }
}

/// Record `change` to `agent_id`'s memories, made by `by`, and tell
/// `observer` of the entry.
///
/// # Errors
/// [`MemoryError::Refused`] when the change can't apply to the agent's
/// memories; [`MemoryError::Kernel`] when the store fails.
pub fn record_memory(
    store: &Arc<dyn Store>,
    agent_id: AgentId,
    change: MemoryChange,
    by: MemoryAuthor,
    observer: Option<&Arc<dyn RecordObserver>>,
) -> Result<MemoryRecorded, MemoryError> {
    let store_err = |e: aura_store_db::StoreError| crate::KernelError::Store(e.to_string());
    store
        .memory_book(agent_id)
        .map_err(store_err)?
        .check(&change)?;
    let subject = match &change {
        MemoryChange::Add { id, .. }
        | MemoryChange::Edit { id, .. }
        | MemoryChange::Remove { id } => Some(*id),
        MemoryChange::Import { .. } => None,
    };
    let turn = current_turn(store.as_ref(), agent_id);
    let payload = MemoryPayload::new(change, by, turn, now_ms());
    let entry = write_system_entry(store, agent_id, &Transaction::memory(agent_id, &payload))?;
    if let Some(observer) = observer {
        observer.on_entry(&entry);
    }
    let memory = match subject {
        Some(id) => store
            .memory_book(agent_id)
            .map_err(store_err)?
            .memories
            .remove(&id),
        None => None,
    };
    Ok(MemoryRecorded {
        seq: entry.seq,
        memory,
    })
}

/// The prompt transaction of `agent_id`'s latest turn, among its last
/// [`TURN_LOOKBACK`] entries.
fn current_turn(store: &dyn Store, agent_id: AgentId) -> Option<Hash> {
    let head = store.get_head_seq(agent_id).ok()?;
    let recent = store
        .scan_record_descending(agent_id, head, TURN_LOOKBACK)
        .ok()?;
    recent
        .into_iter()
        .find(|entry| entry.tx.tx_type == TransactionType::UserPrompt)
        .map(|entry| entry.tx.hash)
}

#[cfg(test)]
mod tests;
