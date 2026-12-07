//! Session checkpoints.
//!
//! The record rebuilds only an agent's prompts and replies; tool calls
//! can't be replayed, so a restart used to lose the model's working
//! context and its todo list. After each turn the agent's surface (the
//! terminal, or the node on a cloud machine) writes what the model saw to
//! `<data_dir>/sessions/<agent>/<started_ms>.json`, with a `current` file
//! naming the session in use. The file is a cache: the record stays the
//! source of truth, entries newer than the checkpoint are replayed on top
//! of it (see [`crate::history::restore`]), and a checkpoint older than
//! the last session start is ignored.

use aura_core_types::AgentId;
use aura_exec_tools::todo::TodoItem;
use aura_model::{ContentBlock, Message, Role};
use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};
use tracing::warn;

/// Format version of checkpoint files.
pub const CHECKPOINT_VERSION: u32 = 1;

/// Name of the file holding the session in use.
const CURRENT: &str = "current";

/// Characters of the first prompt kept as a session's title.
const TITLE_CHARS: usize = 80;

/// Model calls and tokens of a session.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct SessionUsage {
    pub calls: u32,
    pub input_tokens: u64,
    pub cache_read_tokens: u64,
    pub cache_write_tokens: u64,
    pub output_tokens: u64,
    pub cost_usd: f64,
    /// At least one turn used route-aware, already-normalized token buckets.
    /// Such a copy must not be reinterpreted as legacy provider-shaped usage.
    #[serde(default)]
    pub per_call: bool,
    /// Whether any call had a price
    pub priced: bool,
    /// Calls with no known price, which `cost_usd` leaves out. 0 in
    /// checkpoints written before it was kept.
    #[serde(default)]
    pub unpriced_calls: u32,
    /// Prompt of the latest call: what was in the context window
    #[serde(default)]
    pub context_tokens: u64,
    /// Models the calls went to, first use first
    #[serde(default)]
    pub models: Vec<String>,
}

impl SessionUsage {
    /// Add `other` to these totals.
    pub fn add(&mut self, other: &Self) {
        self.calls = self.calls.saturating_add(other.calls);
        self.input_tokens += other.input_tokens;
        self.cache_read_tokens += other.cache_read_tokens;
        self.cache_write_tokens += other.cache_write_tokens;
        self.output_tokens += other.output_tokens;
        self.cost_usd += other.cost_usd;
        self.priced |= other.priced;
        self.per_call |= other.per_call;
        self.unpriced_calls = self.unpriced_calls.saturating_add(other.unpriced_calls);
        if other.calls > 0 {
            self.context_tokens = other.context_tokens;
        }
        for model in &other.models {
            if !self.models.contains(model) {
                self.models.push(model.clone());
            }
        }
    }
}

/// What an agent's model saw at the end of its latest turn.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SessionCheckpoint {
    pub version: u32,
    /// When the session started; names its file
    pub started_ms: u64,
    pub updated_ms: u64,
    /// Head of the agent's record when this was written
    pub record_seq: u64,
    pub messages: Vec<Message>,
    pub todos: Vec<TodoItem>,
    pub usage: SessionUsage,
}

impl SessionCheckpoint {
    /// A checkpoint of the given session state.
    #[must_use]
    pub fn new(
        started_ms: u64,
        record_seq: u64,
        messages: Vec<Message>,
        todos: Vec<TodoItem>,
        usage: SessionUsage,
    ) -> Self {
        Self {
            version: CHECKPOINT_VERSION,
            started_ms,
            updated_ms: now_ms(),
            record_seq,
            messages,
            todos,
            usage,
        }
    }

    /// The first thing the user asked, cut short.
    #[must_use]
    pub fn title(&self) -> String {
        let first = self
            .messages
            .iter()
            .find(|m| m.role == Role::User)
            .map(Message::text_content)
            .unwrap_or_default();
        let line = first.lines().next().unwrap_or("").trim();
        let mut title: String = line.chars().take(TITLE_CHARS).collect();
        if line.chars().count() > TITLE_CHARS {
            title.push('…');
        }
        title
    }
}

/// One saved session, for the `/resume` list.
#[derive(Debug, Clone, PartialEq)]
pub struct SessionListing {
    pub started_ms: u64,
    pub updated_ms: u64,
    pub messages: usize,
    pub title: String,
}

/// An agent's current session without its conversation: when it started,
/// its todo list and what it used ([`Checkpoints::load_current_at_rest`]).
#[derive(Debug, Clone, PartialEq)]
pub struct SessionAtRest {
    pub started_ms: u64,
    pub todos: Vec<TodoItem>,
    pub usage: SessionUsage,
}

/// Where an agent surface keeps session checkpoints.
#[derive(Debug, Clone)]
pub struct Checkpoints {
    root: PathBuf,
}

impl Checkpoints {
    /// Checkpoints under `<data_dir>/sessions`.
    #[must_use]
    pub fn new(data_dir: &Path) -> Self {
        Self {
            root: data_dir.join("sessions"),
        }
    }

    fn agent_dir(&self, agent_id: AgentId) -> PathBuf {
        self.root.join(agent_id.to_hex())
    }

    fn file(&self, agent_id: AgentId, started_ms: u64) -> PathBuf {
        self.agent_dir(agent_id).join(format!("{started_ms}.json"))
    }

    /// Write `checkpoint` and make it the agent's current session. The file
    /// is replaced whole, so a crash leaves the previous checkpoint.
    ///
    /// # Errors
    /// Returns the I/O or serialization error.
    pub async fn save(
        &self,
        agent_id: AgentId,
        checkpoint: &SessionCheckpoint,
    ) -> std::io::Result<()> {
        let mut stored = checkpoint.clone();
        aura_context_compaction::compact_for_storage(&mut stored.messages);
        let bytes = serde_json::to_vec(&stored)?;
        let dir = self.agent_dir(agent_id);
        tokio::fs::create_dir_all(&dir).await?;
        let path = self.file(agent_id, checkpoint.started_ms);
        replace(&path, &bytes).await?;
        replace(
            &dir.join(CURRENT),
            checkpoint.started_ms.to_string().as_bytes(),
        )
        .await
    }

    /// The checkpoint of the session started at `started_ms`.
    #[must_use]
    pub fn load(&self, agent_id: AgentId, started_ms: u64) -> Option<SessionCheckpoint> {
        let path = self.file(agent_id, started_ms);
        let bytes = std::fs::read(&path).ok()?;
        match serde_json::from_slice::<SessionCheckpoint>(&bytes) {
            Ok(checkpoint) if checkpoint.version == CHECKPOINT_VERSION => Some(checkpoint),
            Ok(checkpoint) => {
                warn!(path = %path.display(), version = checkpoint.version, "Unknown checkpoint version");
                None
            }
            Err(e) => {
                warn!(path = %path.display(), error = %e, "Unreadable session checkpoint");
                None
            }
        }
    }

    /// The checkpoint of the agent's current session.
    #[must_use]
    pub fn load_current(&self, agent_id: AgentId) -> Option<SessionCheckpoint> {
        let current = std::fs::read_to_string(self.agent_dir(agent_id).join(CURRENT)).ok()?;
        self.load(agent_id, current.trim().parse().ok()?)
    }

    /// What the agent's current session holds besides its conversation
    /// (the file's other fields are skipped, not kept), for a surface that
    /// shows its todos and usage before the session is opened. `None`
    /// when there is no readable checkpoint of a known version.
    #[must_use]
    pub fn load_current_at_rest(&self, agent_id: AgentId) -> Option<SessionAtRest> {
        /// The fields of a checkpoint file a session at rest needs.
        #[derive(Deserialize)]
        struct AtRest {
            version: u32,
            started_ms: u64,
            #[serde(default)]
            todos: Vec<TodoItem>,
            #[serde(default)]
            usage: SessionUsage,
        }
        let dir = self.agent_dir(agent_id);
        let current = std::fs::read_to_string(dir.join(CURRENT)).ok()?;
        let started_ms: u64 = current.trim().parse().ok()?;
        let path = self.file(agent_id, started_ms);
        let bytes = std::fs::read(&path).ok()?;
        match serde_json::from_slice::<AtRest>(&bytes) {
            Ok(saved) if saved.version == CHECKPOINT_VERSION => Some(SessionAtRest {
                started_ms: saved.started_ms,
                todos: saved.todos,
                usage: saved.usage,
            }),
            Ok(saved) => {
                warn!(path = %path.display(), version = saved.version, "Unknown checkpoint version");
                None
            }
            Err(e) => {
                warn!(path = %path.display(), error = %e, "Unreadable session checkpoint");
                None
            }
        }
    }

    /// The agent's saved sessions other than `except`, newest first.
    #[must_use]
    pub fn list(&self, agent_id: AgentId, except: Option<u64>) -> Vec<SessionListing> {
        let Ok(entries) = std::fs::read_dir(self.agent_dir(agent_id)) else {
            return Vec::new();
        };
        let mut sessions: Vec<SessionListing> = entries
            .filter_map(Result::ok)
            .filter_map(|entry| {
                let name = entry.file_name();
                let started_ms = name.to_str()?.strip_suffix(".json")?.parse::<u64>().ok()?;
                (Some(started_ms) != except).then_some(started_ms)
            })
            .filter_map(|started_ms| self.load(agent_id, started_ms))
            .filter(|checkpoint| !checkpoint.messages.is_empty())
            .map(|checkpoint| SessionListing {
                started_ms: checkpoint.started_ms,
                updated_ms: checkpoint.updated_ms,
                messages: checkpoint.messages.len(),
                title: checkpoint.title(),
            })
            .collect();
        sessions.sort_by_key(|session| std::cmp::Reverse(session.updated_ms));
        sessions
    }
}

/// Write `bytes` to `path` through a temporary file, so readers never see
/// half a file.
async fn replace(path: &Path, bytes: &[u8]) -> std::io::Result<()> {
    let tmp = path.with_extension("tmp");
    tokio::fs::write(&tmp, bytes).await?;
    tokio::fs::rename(&tmp, path).await
}

/// Milliseconds since the Unix epoch.
#[must_use]
pub fn now_ms() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| u64::try_from(d.as_millis()).unwrap_or(u64::MAX))
}

/// Whether `messages` end in a state the model can continue from: no tool
/// call without its result.
#[must_use]
pub fn is_resumable(messages: &[Message]) -> bool {
    let Some(last) = messages.last() else {
        return true;
    };
    !last
        .content
        .iter()
        .any(|block| matches!(block, ContentBlock::ToolUse { .. }))
}

#[cfg(test)]
mod tests;
