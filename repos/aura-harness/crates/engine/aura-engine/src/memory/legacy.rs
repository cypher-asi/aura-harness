//! Memories kept before they were kernel records: the legacy memory
//! store's agent-scope facts, brought into an agent's record once
//! ([`migrate_legacy_facts`]), and the facts the memory pipeline finds
//! afterwards, recorded as kernel memories ([`RecordFactSink`]).
//!
//! # Invariants
//!
//! * A migration is one [`MemoryChange::Import`] transaction of source
//!   [`LEGACY_FACTS`]: atomic, and applied once per agent (the fold
//!   ignores a second import of the source). Legacy rows stay in place.
//! * A fact the pipeline finds is tagged `key:<key>`; finding the key
//!   again edits that memory instead of adding another.

use std::collections::HashMap;
use std::sync::{Mutex, PoisonError};

use aura_context_memory::{FactSink, MemoryScope, MemoryStatus, MemoryStoreApi};
use aura_core_types::memory::{
    ImportedMemory, MemoryAuthor, MemoryChange, MAX_MEMORIES, MAX_MEMORY_CHARS,
};
use aura_core_types::{AgentId, MemoryId};
use aura_exec_tools::memory::MemoryKeeper;
use aura_store_db::ReadStore;

use super::KernelMemory;

/// The source of a migration of legacy agent-scope facts.
pub const LEGACY_FACTS: &str = "legacy-facts";

/// A fact's tag, naming its key.
fn key_tag(key: &str) -> String {
    let tag: String = format!("key:{key}").chars().take(40).collect();
    tag
}

/// A fact as a memory's text: `key: value`, within the cap.
fn fact_text(key: &str, value: &serde_json::Value) -> String {
    let value = match value {
        serde_json::Value::String(text) => text.clone(),
        other => other.to_string(),
    };
    format!("{key}: {value}")
        .chars()
        .take(MAX_MEMORY_CHARS)
        .collect()
}

/// Bring `legacy`'s active agent-scope facts of partition `from` into
/// `to`'s record, once. Returns how many memories it brought; zero when
/// it ran before or there is nothing to bring.
///
/// # Errors
/// When the legacy facts can't be read or the import recorded.
pub fn migrate_legacy_facts<S: ReadStore + ?Sized>(
    keeper: &KernelMemory,
    store: &S,
    legacy: &dyn MemoryStoreApi,
    from: AgentId,
    to: AgentId,
) -> Result<usize, String> {
    let book = store.memory_book(to).map_err(|e| e.to_string())?;
    if book.imports.contains(LEGACY_FACTS) {
        return Ok(0);
    }
    let mut facts = legacy.list_facts(from).map_err(|e| e.to_string())?;
    facts.retain(|fact| {
        fact.continuity.scope == MemoryScope::Agent
            && fact.continuity.status == MemoryStatus::Active
    });
    if facts.is_empty() {
        return Ok(0);
    }
    facts.sort_by(|a, b| b.importance.total_cmp(&a.importance));
    facts.truncate(MAX_MEMORIES.saturating_sub(book.memories.len()));
    let memories: Vec<ImportedMemory> = facts
        .iter()
        .map(|fact| ImportedMemory {
            id: MemoryId::generate(),
            text: fact_text(&fact.key, &fact.value),
            tags: vec![key_tag(&fact.key)],
            created_ms: u64::try_from(fact.created_at.timestamp_millis()).unwrap_or(0),
            migrated_from: Some(fact.fact_id.to_hex()),
        })
        .collect();
    let count = memories.len();
    let change = MemoryChange::Import {
        source: LEGACY_FACTS.to_string(),
        memories,
    };
    keeper
        .record(to, change, MemoryAuthor::Migration)
        .map_err(|e| e.to_string())?;
    tracing::info!(agent = %to, count, "Brought the agent's legacy facts into its record");
    Ok(count)
}

/// The memory pipeline's [`FactSink`]: an agent-scope fact becomes a
/// kernel memory of the agent whose sessions use that memory partition.
pub struct RecordFactSink {
    keeper: KernelMemory,
    /// Memory partition to record agent, as sessions announce them
    agents: Mutex<HashMap<AgentId, AgentId>>,
}

impl RecordFactSink {
    #[must_use]
    pub fn new(keeper: KernelMemory) -> Self {
        Self {
            keeper,
            agents: Mutex::default(),
        }
    }
}

impl FactSink for RecordFactSink {
    fn route(&self, storage_id: AgentId, record: AgentId) {
        let mut agents = self.agents.lock().unwrap_or_else(PoisonError::into_inner);
        agents.insert(storage_id, record);
    }

    fn keep(&self, storage_id: AgentId, key: &str, value: &serde_json::Value) -> bool {
        let agents = self.agents.lock().unwrap_or_else(PoisonError::into_inner);
        let Some(agent) = agents.get(&storage_id).copied() else {
            return false;
        };
        drop(agents);
        let text = fact_text(key, value);
        let tag = key_tag(key);
        let existing = self.keeper.memories(agent).ok().and_then(|memories| {
            memories
                .into_iter()
                .find(|memory| memory.tags.contains(&tag))
        });
        let change = match existing {
            Some(memory) if memory.text == text => return true,
            Some(memory) => MemoryChange::Edit {
                id: memory.id,
                text: Some(text),
                tags: None,
            },
            None => MemoryChange::Add {
                id: MemoryId::generate(),
                text,
                tags: vec![tag],
            },
        };
        match self.keeper.record(agent, change, MemoryAuthor::Extraction) {
            Ok(_) => true,
            Err(error) => {
                tracing::warn!(%agent, %error, "Could not record a fact as a memory");
                false
            }
        }
    }
}

#[cfg(test)]
mod tests;
