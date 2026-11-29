//! An agent's memories for its turns: the tools' [`MemoryKeeper`] over
//! the kernel ([`KernelMemory`]), and the short list of memories each
//! turn's system prompt carries ([`memory_index`]), whose full texts the
//! agent reads with `recall`, as skills load on demand.

use aura_agent_kernel::MemoryError;
pub use aura_agent_kernel::MemoryWriter;
use aura_core_types::memory::{Memory, MemoryAuthor, MemoryChange};
use aura_core_types::AgentId;
use aura_exec_tools::memory::MemoryKeeper;

mod legacy;

pub use legacy::{migrate_legacy_facts, RecordFactSink, LEGACY_FACTS};

/// Longest memory text the list shows; the rest is cut and marked.
const INDEX_TEXT_CHARS: usize = 160;
/// Longest list, in characters (about 400 tokens).
const INDEX_CHARS: usize = 1_600;
/// The list's opening tag.
pub const MEMORY_INDEX_TAG: &str = "<agent_memories>";

/// The memory tools' keeper: each change a kernel transaction in the
/// caller's record.
#[derive(Clone)]
pub struct KernelMemory {
    writer: MemoryWriter,
}

impl KernelMemory {
    /// A keeper recording through `writer`.
    #[must_use]
    pub fn new(writer: MemoryWriter) -> Self {
        Self { writer }
    }

    /// Record `change` to `agent`'s memories, made by `by`.
    ///
    /// # Errors
    /// Why it was refused or couldn't be recorded.
    pub fn record(
        &self,
        agent: AgentId,
        change: MemoryChange,
        by: MemoryAuthor,
    ) -> Result<Option<Memory>, MemoryError> {
        self.writer.record(agent, change, by).map(|r| r.memory)
    }
}

impl MemoryKeeper for KernelMemory {
    fn memories(&self, agent: AgentId) -> Result<Vec<Memory>, String> {
        self.writer
            .store()
            .list_memories(agent)
            .map_err(|e| e.to_string())
    }

    fn change(&self, agent: AgentId, change: MemoryChange) -> Result<Option<Memory>, String> {
        self.record(agent, change, MemoryAuthor::Agent { agent })
            .map_err(|e| e.to_string())
    }
}

/// The list of `memories` a turn's system prompt carries, newest-changed
/// first, each cut to a line, within about 400 tokens; empty without
/// memories, so an agent that has none pays nothing.
#[must_use]
pub fn memory_index(memories: &[Memory]) -> String {
    if memories.is_empty() {
        return String::new();
    }
    let mut sorted: Vec<&Memory> = memories.iter().collect();
    sorted.sort_by_key(|memory| std::cmp::Reverse(memory.changed_seq));
    let mut text = format!(
        "{MEMORY_INDEX_TAG}\nYou have {} memories, kept from earlier turns. The newest are listed \
         by id, cut to a line. Call `recall` for their full text or to search them, `remember` to \
         keep something new, `edit_memory` to correct one and `forget` to drop one.\n",
        memories.len()
    );
    let mut listed = 0;
    for memory in sorted {
        let line = format!("- {} · {}\n", memory.id, cut(&memory.text));
        if text.len() + line.len() > INDEX_CHARS {
            break;
        }
        text.push_str(&line);
        listed += 1;
    }
    if listed < memories.len() {
        text.push_str(&format!(
            "({} more: use `recall`)\n",
            memories.len() - listed
        ));
    }
    text.push_str("</agent_memories>");
    text
}

/// `text` on one line within [`INDEX_TEXT_CHARS`], marked when cut.
fn cut(text: &str) -> String {
    let one_line = text.split_whitespace().collect::<Vec<_>>().join(" ");
    if one_line.chars().count() <= INDEX_TEXT_CHARS {
        return one_line;
    }
    let kept: String = one_line.chars().take(INDEX_TEXT_CHARS - 1).collect();
    format!("{kept}…")
}

/// Add `agent`'s memory list to `prompt`. Returns the text added, for the
/// context panel's Memory bucket (empty when it has none).
pub fn push_memory_index<S: aura_store_db::ReadStore + ?Sized>(
    store: &S,
    agent: AgentId,
    prompt: &mut String,
) -> String {
    let memories = store.list_memories(agent).unwrap_or_else(|error| {
        tracing::warn!(%agent, %error, "Could not read the agent's memories");
        Vec::new()
    });
    let index = memory_index(&memories);
    if !index.is_empty() {
        prompt.push_str("\n\n");
        prompt.push_str(&index);
    }
    index
}

#[cfg(test)]
mod tests {
    use super::*;
    use aura_core_types::MemoryId;
    use aura_store_db::RocksStore;
    use std::sync::Arc;

    #[test]
    fn the_index_lists_newest_first_cut_and_bounded() {
        assert_eq!(memory_index(&[]), "");
        let dir = tempfile::tempdir().unwrap();
        let store = Arc::new(RocksStore::open(dir.path(), false).unwrap());
        let keeper = KernelMemory::new(MemoryWriter::new(store.clone(), None));
        let agent = AgentId::generate();
        for n in 0..40 {
            let text = if n == 39 {
                format!("newest {}", "x".repeat(400))
            } else {
                format!("memory {n}")
            };
            let add = MemoryChange::Add {
                id: MemoryId::generate(),
                text,
                tags: vec![],
            };
            keeper.change(agent, add).unwrap();
        }
        let mut prompt = String::from("base");
        let index = push_memory_index(store.as_ref(), agent, &mut prompt);
        assert!(prompt.ends_with("</agent_memories>"));
        assert!(index.len() <= INDEX_CHARS + 60, "{}", index.len());
        let first = index.lines().nth(2).unwrap();
        assert!(first.contains("newest") && first.ends_with('…'), "{first}");
        assert!(index.contains("more: use `recall`"));
        assert!(index.contains("You have 40 memories"));
    }
}
