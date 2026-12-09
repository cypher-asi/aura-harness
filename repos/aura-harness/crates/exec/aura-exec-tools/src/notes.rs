//! The Notes sidekick's tools: `read_note`, `search_notes` and
//! `edit_note` (`docs/notes.md`). Each runs against the Notes app's
//! notes through a [`NoteKeeper`] the host implements, so this crate
//! needs no store; the host runs them on the hub, so a sidekick placed
//! in the cloud reaches the user's local notes too.
//!
//! `edit_note` takes textcat's three operations (`str_replace`,
//! `replace_all`, `append`) and no path: the chat's own note is the
//! target. The host offers it only while the note's "Let the sidekick
//! edit this note" is on, and refuses read-only, binary and large notes.

use std::sync::Arc;

use async_trait::async_trait;
use aura_core_notes::edit_ops::EditOp;
use aura_core_types::{AgentId, ToolDefinition, ToolResult};

use crate::error::ToolError;
use crate::tool::{Tool, ToolContext};

/// Read a note.
pub const READ_NOTE_TOOL_NAME: &str = "read_note";
/// Search the notes.
pub const SEARCH_NOTES_TOOL_NAME: &str = "search_notes";
/// Edit the chat's note.
pub const EDIT_NOTE_TOOL_NAME: &str = "edit_note";
/// Every note tool.
pub const NOTE_TOOL_NAMES: [&str; 3] = [
    READ_NOTE_TOOL_NAME,
    SEARCH_NOTES_TOOL_NAME,
    EDIT_NOTE_TOOL_NAME,
];

/// Where the note tools read and change notes. Each call says which
/// agent made it: the host knows the note that agent's chat belongs to.
pub trait NoteKeeper: Send + Sync {
    /// The text of `note` (`root:path`), or of the chat's own note when
    /// `None`, with a line saying which note it is.
    ///
    /// # Errors
    /// Why it can't be read, for the model.
    fn read(&self, agent: AgentId, note: Option<&str>) -> Result<String, String>;

    /// Notes whose name, tags or text hold `query`, one per line.
    ///
    /// # Errors
    /// Why the search failed, for the model.
    fn search(&self, agent: AgentId, query: &str) -> Result<String, String>;

    /// Make `op` on the chat's note; what changed.
    ///
    /// # Errors
    /// Why it was refused (the switch is off, a missing or ambiguous
    /// anchor, a read-only, binary or too large note), for the model.
    fn edit(&self, agent: AgentId, op: EditOp) -> Result<String, String>;
}

/// The three tools, sharing `keeper`.
#[must_use]
pub fn note_tools(keeper: &Arc<dyn NoteKeeper>) -> Vec<Box<dyn Tool>> {
    NOTE_TOOL_NAMES
        .into_iter()
        .map(|name| {
            Box::new(NoteTool {
                name,
                keeper: Arc::clone(keeper),
            }) as Box<dyn Tool>
        })
        .collect()
}

/// The definitions a sidekick's turn gets: reading and searching always,
/// editing only when `may_edit`.
#[must_use]
pub fn note_tool_definitions(may_edit: bool) -> Vec<ToolDefinition> {
    NOTE_TOOL_NAMES
        .into_iter()
        .filter(|name| may_edit || *name != EDIT_NOTE_TOOL_NAME)
        .filter_map(definition)
        .collect()
}

/// Whether `name` is a note tool.
#[must_use]
pub fn is_note_tool(name: &str) -> bool {
    NOTE_TOOL_NAMES.contains(&name)
}

/// The definition of note tool `name`.
#[must_use]
pub fn definition(name: &str) -> Option<ToolDefinition> {
    let (description, schema) = match name {
        READ_NOTE_TOOL_NAME => (
            "Read a note of the user's Notes: the chat's own note when `note` is left out, \
             or another by its `root:path` as search_notes lists it.",
            serde_json::json!({"type": "object", "properties": {
                "note": {"type": "string", "description": "`root:path` of the note; leave out for this chat's note"}
            }}),
        ),
        SEARCH_NOTES_TOOL_NAME => (
            "Search the user's notes by name, #tag, @mention and text. Lists matching notes \
             as `root:path` with the lines that match.",
            serde_json::json!({"type": "object", "properties": {
                "query": {"type": "string", "description": "What to look for"}
            }, "required": ["query"]}),
        ),
        EDIT_NOTE_TOOL_NAME => (
            "Edit this chat's note. `str_replace` replaces `old_str`, which must occur exactly \
             once, with `new_str`; `replace_all` replaces every occurrence; `append` adds `text` \
             at the end. Quote the note's text exactly; read it first if unsure. The user sees \
             the change at once and can undo it.",
            edit_schema(),
        ),
        _ => return None,
    };
    Some(ToolDefinition::new(name, description, schema))
}

fn edit_schema() -> serde_json::Value {
    serde_json::json!({"type": "object", "properties": {
        "command": {"type": "string", "enum": ["str_replace", "replace_all", "append"]},
        "old_str": {"type": "string", "description": "The exact text to replace"},
        "new_str": {"type": "string", "description": "What replaces it"},
        "text": {"type": "string", "description": "For append: what to add"}
    }, "required": ["command"]})
}

/// Run note tool `tool` for `agent` with `args` on `keeper`: what a
/// local kernel's tool and the hub's route for cloud agents share.
///
/// # Errors
/// Bad arguments and the keeper's refusals, for the model.
pub fn call(
    keeper: &dyn NoteKeeper,
    agent: AgentId,
    tool: &str,
    args: &serde_json::Value,
) -> Result<String, String> {
    match tool {
        READ_NOTE_TOOL_NAME => keeper.read(agent, args.get("note").and_then(|v| v.as_str())),
        SEARCH_NOTES_TOOL_NAME => {
            let query = args
                .get("query")
                .and_then(|v| v.as_str())
                .filter(|q| !q.trim().is_empty())
                .ok_or("give a `query`")?;
            keeper.search(agent, query)
        }
        EDIT_NOTE_TOOL_NAME => {
            let op: EditOp = serde_json::from_value(args.clone())
                .map_err(|e| format!("edit_note's arguments: {e}"))?;
            keeper.edit(agent, op)
        }
        other => Err(format!("no note tool {other}")),
    }
}

struct NoteTool {
    name: &'static str,
    keeper: Arc<dyn NoteKeeper>,
}

#[async_trait]
impl Tool for NoteTool {
    fn name(&self) -> &str {
        self.name
    }

    fn definition(&self) -> ToolDefinition {
        definition(self.name)
            .unwrap_or_else(|| ToolDefinition::new(self.name, "", serde_json::json!({})))
    }

    async fn execute(
        &self,
        ctx: &ToolContext,
        args: serde_json::Value,
    ) -> Result<ToolResult, ToolError> {
        let agent = ctx
            .caller_agent_id
            .ok_or_else(|| ToolError::ToolDisabled("notes need an agent".into()))?;
        let keeper = Arc::clone(&self.keeper);
        let name = self.name;
        // The keeper reads and writes files: off the async threads.
        let ran = tokio::task::spawn_blocking(move || call(keeper.as_ref(), agent, name, &args))
            .await
            .map_err(|e| ToolError::InvalidArguments(format!("{name} stopped: {e}")))?;
        let text = ran.map_err(ToolError::InvalidArguments)?;
        Ok(ToolResult::success(self.name, text))
    }
}

#[cfg(test)]
mod tests;
