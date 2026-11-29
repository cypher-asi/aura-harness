//! The memory tools: `remember`, `edit_memory`, `forget` and `recall`.
//! Each change becomes a kernel transaction in the caller's record; the
//! host does that behind [`MemoryKeeper`], so this crate needs no store.

use std::collections::HashSet;
use std::sync::Arc;

use async_trait::async_trait;
use aura_core_types::memory::{Memory, MemoryChange};
use aura_core_types::{AgentId, MemoryId, ToolDefinition, ToolResult};

use crate::error::ToolError;
use crate::tool::{Tool, ToolContext};

pub const REMEMBER_TOOL_NAME: &str = "remember";
pub const EDIT_MEMORY_TOOL_NAME: &str = "edit_memory";
pub const FORGET_TOOL_NAME: &str = "forget";
pub const RECALL_TOOL_NAME: &str = "recall";
/// The memory tools, kept through a permanent agent's `tools:` list.
pub const MEMORY_TOOL_NAMES: [&str; 4] = [
    REMEMBER_TOOL_NAME,
    EDIT_MEMORY_TOOL_NAME,
    FORGET_TOOL_NAME,
    RECALL_TOOL_NAME,
];
/// Most memories `recall` returns.
const RECALL_LIMIT: usize = 20;

/// Where the memory tools read and change an agent's memories.
pub trait MemoryKeeper: Send + Sync {
    /// The memories `agent` has.
    ///
    /// # Errors
    /// When they can't be read.
    fn memories(&self, agent: AgentId) -> Result<Vec<Memory>, String>;

    /// Record `change`, made by `agent`, as a kernel transaction; the
    /// memory as it is after, `None` once removed.
    ///
    /// # Errors
    /// Why it was refused or couldn't be recorded.
    fn change(&self, agent: AgentId, change: MemoryChange) -> Result<Option<Memory>, String>;
}

/// The four memory tools, sharing `keeper`.
#[must_use]
pub fn memory_tools(keeper: &Arc<dyn MemoryKeeper>) -> Vec<Box<dyn Tool>> {
    [
        MemoryOp::Remember,
        MemoryOp::Edit,
        MemoryOp::Forget,
        MemoryOp::Recall,
    ]
    .into_iter()
    .map(|op| {
        Box::new(MemoryTool {
            op,
            keeper: Arc::clone(keeper),
        }) as Box<dyn Tool>
    })
    .collect()
}

/// The four tools' definitions, for hosts that offer them without the tools.
#[must_use]
pub fn memory_tool_definitions() -> Vec<ToolDefinition> {
    [
        MemoryOp::Remember,
        MemoryOp::Edit,
        MemoryOp::Forget,
        MemoryOp::Recall,
    ]
    .into_iter()
    .map(MemoryOp::definition)
    .collect()
}

#[derive(Debug, Clone, Copy)]
enum MemoryOp {
    Remember,
    Edit,
    Forget,
    Recall,
}

impl MemoryOp {
    const fn name(self) -> &'static str {
        match self {
            Self::Remember => REMEMBER_TOOL_NAME,
            Self::Edit => EDIT_MEMORY_TOOL_NAME,
            Self::Forget => FORGET_TOOL_NAME,
            Self::Recall => RECALL_TOOL_NAME,
        }
    }

    fn definition(self) -> ToolDefinition {
        let tags = serde_json::json!({"type": "array", "items": {"type": "string"}, "description": "Short labels to find it by (at most 8)"});
        let id = serde_json::json!({"type": "string", "description": "The memory's id, as your memories list it"});
        let (description, properties, required): (&str, serde_json::Value, Vec<&str>) = match self {
            Self::Remember => (
                "Keep something worth knowing in later turns and conversations: a fact about \
                 the project, a decision, a preference. One memory per fact, in a sentence.",
                serde_json::json!({"text": {"type": "string", "description": "What to remember"}, "tags": tags}),
                vec!["text"],
            ),
            Self::Edit => (
                "Change one of your memories when it's out of date or wrong.",
                serde_json::json!({"id": id, "text": {"type": "string", "description": "Its new text"}, "tags": tags}),
                vec!["id"],
            ),
            Self::Forget => (
                "Remove one of your memories that no longer holds.",
                serde_json::json!({"id": id}),
                vec!["id"],
            ),
            Self::Recall => (
                "Read your memories in full: those matching `query`, one by `id`, or those \
                 with `tag`; with nothing, the most recently changed.",
                serde_json::json!({"query": {"type": "string"}, "id": id, "tag": {"type": "string"}}),
                vec![],
            ),
        };
        ToolDefinition::new(
            self.name(),
            description,
            serde_json::json!({"type": "object", "properties": properties, "required": required}),
        )
    }
}

struct MemoryTool {
    op: MemoryOp,
    keeper: Arc<dyn MemoryKeeper>,
}

#[async_trait]
impl Tool for MemoryTool {
    fn name(&self) -> &str {
        self.op.name()
    }

    fn definition(&self) -> ToolDefinition {
        self.op.definition()
    }

    async fn execute(
        &self,
        ctx: &ToolContext,
        args: serde_json::Value,
    ) -> Result<ToolResult, ToolError> {
        let agent = ctx
            .caller_agent_id
            .ok_or_else(|| ToolError::ToolDisabled("memories need an agent".into()))?;
        let text = match self.op {
            MemoryOp::Recall => self.recall(agent, &args)?,
            op => self.change(agent, op, &args)?,
        };
        Ok(ToolResult::success(self.op.name(), text))
    }
}

impl MemoryTool {
    fn change(
        &self,
        agent: AgentId,
        op: MemoryOp,
        args: &serde_json::Value,
    ) -> Result<String, ToolError> {
        let change = match op {
            MemoryOp::Remember => MemoryChange::Add {
                id: MemoryId::generate(),
                text: string(args, "text").ok_or_else(|| invalid("give the memory's `text`"))?,
                tags: tags(args).unwrap_or_default(),
            },
            MemoryOp::Edit => MemoryChange::Edit {
                id: memory_id(args)?,
                text: string(args, "text"),
                tags: tags(args),
            },
            MemoryOp::Forget => MemoryChange::Remove {
                id: memory_id(args)?,
            },
            MemoryOp::Recall => return Err(invalid("not a change")),
        };
        let memory = self
            .keeper
            .change(agent, change)
            .map_err(ToolError::InvalidArguments)?;
        Ok(match (op, memory) {
            (MemoryOp::Forget, _) | (_, None) => "Forgotten.".to_string(),
            (MemoryOp::Remember, Some(memory)) => format!("Remembered as {}.", memory.id),
            (_, Some(memory)) => format!("Now: {}", line(&memory)),
        })
    }

    fn recall(&self, agent: AgentId, args: &serde_json::Value) -> Result<String, ToolError> {
        let mut memories = self
            .keeper
            .memories(agent)
            .map_err(ToolError::InvalidArguments)?;
        if let Some(id) = string(args, "id") {
            memories.retain(|m| m.id.to_hex() == id);
        }
        if let Some(tag) = string(args, "tag") {
            memories.retain(|m| m.tags.iter().any(|t| t.eq_ignore_ascii_case(&tag)));
        }
        let query = string(args, "query").map(|q| words(&q)).unwrap_or_default();
        let score = |memory: &Memory| words(&memory.text).intersection(&query).count();
        if !query.is_empty() {
            memories.retain(|m| score(m) > 0);
        }
        memories.sort_by(|a, b| {
            score(b)
                .cmp(&score(a))
                .then(b.changed_seq.cmp(&a.changed_seq))
        });
        if memories.is_empty() {
            return Ok("No memories match.".to_string());
        }
        let shown: Vec<String> = memories.iter().take(RECALL_LIMIT).map(line).collect();
        Ok(shown.join("\n"))
    }
}

/// `memory` in full, on one line.
fn line(memory: &Memory) -> String {
    let tags = if memory.tags.is_empty() {
        String::new()
    } else {
        format!(" [{}]", memory.tags.join(", "))
    };
    format!("{} · {}{tags}", memory.id, memory.text)
}

fn words(text: &str) -> HashSet<String> {
    text.split(|c: char| !c.is_alphanumeric())
        .filter(|w| w.chars().count() > 2)
        .map(str::to_lowercase)
        .collect()
}

fn invalid(why: &str) -> ToolError {
    ToolError::InvalidArguments(why.to_string())
}

fn string(args: &serde_json::Value, key: &str) -> Option<String> {
    args.get(key)
        .and_then(serde_json::Value::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_string)
}

fn tags(args: &serde_json::Value) -> Option<Vec<String>> {
    let tags = args.get("tags")?.as_array()?;
    Some(
        tags.iter()
            .filter_map(serde_json::Value::as_str)
            .map(|t| t.trim().to_string())
            .filter(|t| !t.is_empty())
            .collect(),
    )
}

fn memory_id(args: &serde_json::Value) -> Result<MemoryId, ToolError> {
    let id = string(args, "id").ok_or_else(|| invalid("give the memory's `id`"))?;
    MemoryId::from_hex(&id)
        .map_err(|_| invalid("that is not a memory id: use one your memories list"))
}

#[cfg(test)]
mod tests;
