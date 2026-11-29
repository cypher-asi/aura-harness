//! An agent's memories as records of the agent: every add, edit and
//! removal is a [`SystemKind::Memory`] transaction ([`MemoryPayload`]),
//! and [`MemoryBook::apply`] folds them, in sequence order, into the
//! memories the agent has.
//!
//! # Invariants
//!
//! * The fold is pure and total: any log folds to one state, and replay
//!   never fails. A change it can't apply (an add of an id already there,
//!   an edit or removal of a missing id, text or tags past the caps, an
//!   add past [`MAX_MEMORIES`]) is kept in the log and changes nothing.
//! * A removal keeps the memory's history: its transactions stay in the
//!   record; only the folded state drops it.
//! * An [`MemoryChange::Import`] of a source already imported changes
//!   nothing, so a migration applies once.

use std::collections::{BTreeMap, BTreeSet};

use serde::{Deserialize, Serialize};

use super::SystemKind;
use crate::ids::{AgentId, Hash, MemoryId};

/// Longest memory text, in characters.
pub const MAX_MEMORY_CHARS: usize = 2_000;
/// Most tags on one memory.
pub const MAX_MEMORY_TAGS: usize = 8;
/// Longest tag, in characters.
pub const MAX_TAG_CHARS: usize = 40;
/// Most memories an agent holds at once.
pub const MAX_MEMORIES: usize = 500;

/// Who made a memory change.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum MemoryAuthor {
    /// An agent, with its memory tools
    Agent { agent: AgentId },
    /// The user, from the app
    User,
    /// The memory pipeline, from what a turn said
    Extraction,
    /// A migration of memories kept before they were records
    Migration,
}

/// One memory brought in by an [`MemoryChange::Import`].
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ImportedMemory {
    pub id: MemoryId,
    pub text: String,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub tags: Vec<String>,
    /// When it was first made, before the import
    pub created_ms: u64,
    /// What it was before, such as a legacy fact's id
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub migrated_from: Option<String>,
}

/// A change to an agent's memories.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "op", rename_all = "snake_case")]
pub enum MemoryChange {
    Add {
        id: MemoryId,
        text: String,
        #[serde(default, skip_serializing_if = "Vec::is_empty")]
        tags: Vec<String>,
    },
    /// New text, new tags, or both; `None` keeps what was there
    Edit {
        id: MemoryId,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        text: Option<String>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        tags: Option<Vec<String>>,
    },
    Remove {
        id: MemoryId,
    },
    /// Many memories at once, from `source` (a migration); applies once
    /// per source
    Import {
        source: String,
        memories: Vec<ImportedMemory>,
    },
}

impl MemoryChange {
    /// The memories the change is about.
    #[must_use]
    pub fn ids(&self) -> Vec<MemoryId> {
        match self {
            Self::Add { id, .. } | Self::Edit { id, .. } | Self::Remove { id } => vec![*id],
            Self::Import { memories, .. } => memories.iter().map(|m| m.id).collect(),
        }
    }
}

/// Payload of a [`SystemKind::Memory`] transaction.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct MemoryPayload {
    /// Always [`SystemKind::Memory`].
    pub system_kind: SystemKind,
    pub change: MemoryChange,
    pub by: MemoryAuthor,
    /// The prompt transaction of the turn that made it, if any
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub turn: Option<Hash>,
    /// When it was made
    pub at_ms: u64,
}

impl MemoryPayload {
    #[must_use]
    pub const fn new(
        change: MemoryChange,
        by: MemoryAuthor,
        turn: Option<Hash>,
        at_ms: u64,
    ) -> Self {
        Self {
            system_kind: SystemKind::Memory,
            change,
            by,
            turn,
            at_ms,
        }
    }

    /// The payload as stored on the transaction.
    #[must_use]
    pub fn to_bytes(&self) -> Vec<u8> {
        // Ids, strings and enums always serialize.
        serde_json::to_vec(self).unwrap_or_default()
    }

    /// Read a stored payload; `None` for any other system payload.
    #[must_use]
    pub fn from_bytes(bytes: &[u8]) -> Option<Self> {
        serde_json::from_slice::<Self>(bytes)
            .ok()
            .filter(|payload| payload.system_kind == SystemKind::Memory)
    }
}

/// One memory as the agent has it now.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Memory {
    pub id: MemoryId,
    pub text: String,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub tags: Vec<String>,
    pub created_ms: u64,
    /// The record entry that made it
    pub created_seq: u64,
    pub created_by: MemoryAuthor,
    pub changed_ms: u64,
    /// The record entry of its latest change
    pub changed_seq: u64,
    pub changed_by: MemoryAuthor,
}

/// What [`MemoryBook::apply`] did.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Applied {
    /// Memories made or changed
    pub written: Vec<MemoryId>,
    /// Memories removed
    pub removed: Vec<MemoryId>,
    /// An import source newly applied
    pub imported: Option<String>,
}

impl Applied {
    /// Whether the change changed nothing.
    #[must_use]
    pub fn is_ignored(&self) -> bool {
        self.written.is_empty() && self.removed.is_empty() && self.imported.is_none()
    }
}

/// Why a change can't be applied; the kernel refuses it before writing.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum MemoryRefusal {
    #[error("a memory's text must be 1 to {MAX_MEMORY_CHARS} characters")]
    Text,
    #[error("a memory takes at most {MAX_MEMORY_TAGS} tags of up to {MAX_TAG_CHARS} characters")]
    Tags,
    #[error("there is no memory {0}")]
    Missing(MemoryId),
    #[error("memory {0} exists already")]
    Exists(MemoryId),
    #[error("an agent keeps at most {MAX_MEMORIES} memories: forget one first")]
    Full,
    #[error("the memories of `{0}` were imported already")]
    Imported(String),
}

/// An agent's memories: the fold of its memory transactions.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct MemoryBook {
    pub memories: BTreeMap<MemoryId, Memory>,
    /// Import sources applied
    #[serde(default)]
    pub imports: BTreeSet<String>,
}

impl MemoryBook {
    /// Whether `change` would change the book, and if not, why.
    ///
    /// # Errors
    /// The [`MemoryRefusal`] that makes [`Self::apply`] ignore it.
    pub fn check(&self, change: &MemoryChange) -> Result<(), MemoryRefusal> {
        match change {
            MemoryChange::Add { id, text, tags } => {
                check_text(text)?;
                check_tags(tags)?;
                if self.memories.contains_key(id) {
                    return Err(MemoryRefusal::Exists(*id));
                }
                if self.memories.len() >= MAX_MEMORIES {
                    return Err(MemoryRefusal::Full);
                }
            }
            MemoryChange::Edit { id, text, tags } => {
                if let Some(text) = text {
                    check_text(text)?;
                }
                if let Some(tags) = tags {
                    check_tags(tags)?;
                }
                if !self.memories.contains_key(id) {
                    return Err(MemoryRefusal::Missing(*id));
                }
            }
            MemoryChange::Remove { id } => {
                if !self.memories.contains_key(id) {
                    return Err(MemoryRefusal::Missing(*id));
                }
            }
            MemoryChange::Import { source, .. } => {
                if self.imports.contains(source) {
                    return Err(MemoryRefusal::Imported(source.clone()));
                }
            }
        }
        Ok(())
    }

    /// Fold `payload`, the memory transaction at record entry `seq`.
    pub fn apply(&mut self, seq: u64, payload: &MemoryPayload) -> Applied {
        let mut applied = Applied::default();
        if self.check(&payload.change).is_err() {
            return applied;
        }
        let (at, by) = (payload.at_ms, payload.by);
        match &payload.change {
            MemoryChange::Add { id, text, tags } => {
                let memory = Memory {
                    id: *id,
                    text: text.trim().to_string(),
                    tags: tags.clone(),
                    created_ms: at,
                    created_seq: seq,
                    created_by: by,
                    changed_ms: at,
                    changed_seq: seq,
                    changed_by: by,
                };
                self.memories.insert(*id, memory);
                applied.written.push(*id);
            }
            MemoryChange::Edit { id, text, tags } => {
                if let Some(memory) = self.memories.get_mut(id) {
                    if let Some(text) = text {
                        memory.text = text.trim().to_string();
                    }
                    if let Some(tags) = tags {
                        memory.tags.clone_from(tags);
                    }
                    memory.changed_ms = at;
                    memory.changed_seq = seq;
                    memory.changed_by = by;
                    applied.written.push(*id);
                }
            }
            MemoryChange::Remove { id } => {
                self.memories.remove(id);
                applied.removed.push(*id);
            }
            MemoryChange::Import { source, memories } => {
                for imported in memories {
                    if self.import_one(seq, payload, imported) {
                        applied.written.push(imported.id);
                    }
                }
                self.imports.insert(source.clone());
                applied.imported = Some(source.clone());
            }
        }
        applied
    }

    /// Add `imported` as made at its own time and changed by the import;
    /// skipped when it's invalid, its id exists or the book is full.
    fn import_one(&mut self, seq: u64, payload: &MemoryPayload, imported: &ImportedMemory) -> bool {
        let valid = check_text(&imported.text).is_ok() && check_tags(&imported.tags).is_ok();
        if !valid || self.memories.contains_key(&imported.id) || self.memories.len() >= MAX_MEMORIES
        {
            return false;
        }
        let memory = Memory {
            id: imported.id,
            text: imported.text.trim().to_string(),
            tags: imported.tags.clone(),
            created_ms: imported.created_ms,
            created_seq: seq,
            created_by: payload.by,
            changed_ms: payload.at_ms,
            changed_seq: seq,
            changed_by: payload.by,
        };
        self.memories.insert(imported.id, memory);
        true
    }
}

fn check_text(text: &str) -> Result<(), MemoryRefusal> {
    let chars = text.trim().chars().count();
    if chars == 0 || chars > MAX_MEMORY_CHARS {
        return Err(MemoryRefusal::Text);
    }
    Ok(())
}

fn check_tags(tags: &[String]) -> Result<(), MemoryRefusal> {
    let bad = |tag: &String| tag.trim().is_empty() || tag.chars().count() > MAX_TAG_CHARS;
    if tags.len() > MAX_MEMORY_TAGS || tags.iter().any(bad) {
        return Err(MemoryRefusal::Tags);
    }
    Ok(())
}

#[cfg(test)]
mod tests;
