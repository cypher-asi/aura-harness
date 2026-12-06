//! `todo_write`: the model's working plan for a long task.
//!
//! The tool itself is stateless — it validates the arguments and echoes
//! the items back. The agent loop owns the current list (it applies
//! each call with [`apply_todo_write`]) so the plan survives context
//! compaction and drives "keep going while items are open".

use async_trait::async_trait;
use aura_core_types::{TodoProof, ToolDefinition, ToolResult};
use serde::{Deserialize, Serialize};

use crate::agents::task::TASK_TOOL_NAME;
use crate::error::ToolError;
use crate::tool::{Tool, ToolContext};

mod assigned;
mod by_user;
mod moves;
mod reports;
mod waits;
pub use assigned::{assigned_member, name_assignee, ASSIGNED_TO};
pub use by_user::{
    delete_todo, reword_todo, todo_deleted_line, todo_edited_line, user_edit_note, UserEdit,
};
pub use moves::{add_todo, move_out, moved_content, todo_added_note, todo_moved_note, MOVED_TO};
pub use reports::{
    apply_reports, cancel_task, fail_branch, land_branch, prove_marked, queue_failed_line,
    queue_failures, queue_landed_line, queue_landings, report_task, reported_pushes,
    task_cancelled_line, task_report_line, task_reports, TaskReport,
};
pub use waits::{paths_overlap, sharing_paths, startable, waits_for};

/// Tool name used for dispatch and for spotting calls in a transcript.
pub const TODO_WRITE_TOOL_NAME: &str = "todo_write";

/// Lifecycle of one todo item.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum TodoStatus {
    /// Not started.
    #[default]
    Pending,
    /// Being worked on now.
    InProgress,
    /// Done.
    Completed,
    /// Dropped; no longer needed.
    Cancelled,
}

impl TodoStatus {
    /// Whether the item still needs work.
    #[must_use]
    pub fn is_open(self) -> bool {
        matches!(self, Self::Pending | Self::InProgress)
    }

    /// Done or dropped: nothing left to do.
    #[must_use]
    pub const fn is_closed(self) -> bool {
        matches!(self, Self::Completed | Self::Cancelled)
    }

    /// `[ ]`, `[~]`, `[x]` or `[-]`.
    #[must_use]
    pub const fn checkbox(self) -> &'static str {
        self.marker()
    }

    const fn marker(self) -> &'static str {
        match self {
            Self::Pending => "[ ]",
            Self::InProgress => "[~]",
            Self::Completed => "[x]",
            Self::Cancelled => "[-]",
        }
    }
}

/// One item on the todo list.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct TodoItem {
    /// Stable identifier the model uses to update the item.
    pub id: String,
    /// What needs doing.
    pub content: String,
    /// Current status.
    pub status: TodoStatus,
    /// The permanent agent a `task` call gave it to, if any.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub assignee: Option<String>,
    /// What shows it was really done: its agent's report, or its push
    /// landing ([`reports`]). Marking it completed adds none.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub proof: Option<TodoProof>,
    /// What only the user can do for it, when nobody else can move it: a
    /// credential, money, accepting lost work, or an action on their own
    /// computer. The harness doesn't push an agent on such an item.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub needs_user: Option<String>,
    /// The id of the item it can only start after; it waits while that
    /// one is open ([`waits_for`]).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub after: Option<String>,
    /// The paths it changes, files or folders inside the project (a
    /// trailing `/**` or a glob's folder counts as the folder); it waits
    /// while another item that changes any of them is in progress
    /// ([`sharing_paths`]).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub paths: Vec<String>,
}

#[derive(Deserialize)]
struct TodoWriteArgs {
    todos: Vec<TodoPatch>,
    #[serde(default)]
    merge: bool,
}

#[derive(Deserialize)]
struct TodoPatch {
    id: String,
    #[serde(default)]
    content: Option<String>,
    #[serde(default)]
    status: Option<TodoStatus>,
    /// `Some("")` clears it
    #[serde(default)]
    needs_user: Option<String>,
    /// `Some("")` clears it
    #[serde(default)]
    after: Option<String>,
    /// `Some([])` clears them
    #[serde(default)]
    paths: Option<Vec<String>>,
}

/// `paths` trimmed, without the empty ones.
fn listed(paths: &[String]) -> Vec<String> {
    paths
        .iter()
        .map(String::as_str)
        .filter_map(filled)
        .collect()
}

/// `text` trimmed, or `None` when that leaves nothing.
fn filled(text: &str) -> Option<String> {
    let text = text.trim();
    (!text.is_empty()).then(|| text.to_string())
}

/// Apply one `todo_write` call to `current` and return the new list.
///
/// With `merge: false` the call replaces the list, so every item needs
/// content; an item keeping the id of one it replaces keeps its assignee.
/// With `merge: true` items are matched by id: matching items get the
/// supplied fields, unknown ids are appended. An item kept with its id
/// keeps its proof until it is opened again. A closed item waits on
/// nobody, so it loses its `needs_user`.
///
/// # Errors
/// Returns a message for the model when the arguments are malformed.
pub fn apply_todo_write(
    current: &[TodoItem],
    args: &serde_json::Value,
) -> Result<Vec<TodoItem>, String> {
    let parsed: TodoWriteArgs = serde_json::from_value(args.clone())
        .map_err(|e| format!("invalid todo_write arguments: {e}"))?;

    let mut next: Vec<TodoItem> = if parsed.merge {
        current.to_vec()
    } else {
        Vec::new()
    };
    for patch in parsed.todos {
        if patch.id.trim().is_empty() {
            return Err("every todo needs a non-empty id".into());
        }
        if let Some(existing) = next.iter_mut().find(|item| item.id == patch.id) {
            update(existing, patch);
            continue;
        }
        let Some(content) = patch.content.filter(|c| !c.trim().is_empty()) else {
            return Err(format!("new todo '{}' needs content", patch.id));
        };
        let kept = current.iter().find(|item| item.id == patch.id);
        let status = patch.status.unwrap_or(TodoStatus::Pending);
        next.push(TodoItem {
            id: patch.id,
            content,
            status,
            assignee: kept.and_then(|item| item.assignee.clone()),
            proof: kept
                .filter(|_| !status.is_open())
                .and_then(|item| item.proof.clone()),
            needs_user: patch
                .needs_user
                .as_deref()
                .and_then(filled)
                .filter(|_| status.is_open()),
            after: patch.after.as_deref().and_then(filled),
            paths: patch.paths.as_deref().map(listed).unwrap_or_default(),
        });
    }
    Ok(next)
}

/// `existing` with the fields `patch` supplies.
fn update(existing: &mut TodoItem, patch: TodoPatch) {
    if let Some(content) = patch.content {
        existing.content = content;
    }
    if let Some(status) = patch.status {
        existing.status = status;
        if status.is_open() {
            existing.proof = None;
        }
    }
    if let Some(what) = patch.needs_user {
        existing.needs_user = filled(&what);
    }
    if let Some(after) = patch.after {
        existing.after = filled(&after);
    }
    if let Some(paths) = patch.paths {
        existing.paths = listed(&paths);
    }
    if !existing.status.is_open() {
        existing.needs_user = None;
    }
}

/// The tool a channel coordinator hands work to another agent with. Like
/// `task` it can name the todo it does; the agent's report arrives later,
/// in the coordinator's inbox.
pub const ASSIGN_TOOL_NAME: &str = "assign";

/// The todo a `task` or `assign` call to `tool` with `args` does (its
/// `todo_id`), and whether the call's result is the agent's report:
/// `false` for a detached task or an assignment, whose report arrives
/// later. `None` for other tools and calls that name no todo.
#[must_use]
pub fn task_todo<'a>(tool: &str, args: &'a serde_json::Value) -> Option<(&'a str, bool)> {
    if tool != TASK_TOOL_NAME && tool != ASSIGN_TOOL_NAME {
        return None;
    }
    let id = args
        .get("todo_id")
        .and_then(serde_json::Value::as_str)
        .map(str::trim)
        .filter(|id| !id.is_empty())?;
    let detached = args.get("spawn_mode").and_then(serde_json::Value::as_str) == Some("detached");
    Some((id, tool == TASK_TOOL_NAME && !detached))
}

/// `current` with the todo a `task` or `assign` call to `tool` with
/// `args` does given to its agent and in progress, or `None` when the
/// call names no listed todo. An agent has it now, so it no longer waits
/// on the user.
#[must_use]
pub fn assign_task(
    current: &[TodoItem],
    tool: &str,
    args: &serde_json::Value,
) -> Option<Vec<TodoItem>> {
    let (id, _) = task_todo(tool, args)?;
    let agent = ["subagent_type", "to", "agent"]
        .iter()
        .filter_map(|key| args.get(key).and_then(serde_json::Value::as_str))
        .map(str::trim)
        .find(|agent| !agent.is_empty())
        .unwrap_or_default();
    let mut next = current.to_vec();
    let item = next.iter_mut().find(|item| item.id == id)?;
    item.status = TodoStatus::InProgress;
    // Work handed out again proves nothing yet.
    item.proof = None;
    item.needs_user = None;
    if !agent.is_empty() {
        item.assignee = Some(agent.to_string());
    }
    Some(next)
}

/// Check a `todo_write` call without knowing the current list. A merge
/// may update an existing id without content, so only a replacement
/// can be checked for content here.
///
/// # Errors
/// Returns a message for the model when the arguments are malformed.
pub fn validate_todo_write(args: &serde_json::Value) -> Result<(), String> {
    let merge = args
        .get("merge")
        .and_then(serde_json::Value::as_bool)
        .unwrap_or(false);
    if merge {
        let parsed: TodoWriteArgs = serde_json::from_value(args.clone())
            .map_err(|e| format!("invalid todo_write arguments: {e}"))?;
        if parsed.todos.iter().any(|patch| patch.id.trim().is_empty()) {
            return Err("every todo needs a non-empty id".into());
        }
        Ok(())
    } else {
        apply_todo_write(&[], args).map(|_| ())
    }
}

/// Whether any item still needs work.
#[must_use]
pub fn has_open_todos(todos: &[TodoItem]) -> bool {
    todos.iter().any(|item| item.status.is_open())
}

/// Plain-text checklist, one item per line.
#[must_use]
pub fn render_todos(todos: &[TodoItem]) -> String {
    let mut out = String::new();
    for item in todos {
        out.push_str(item.status.marker());
        out.push(' ');
        out.push_str(&item.content);
        out.push_str(" (id: ");
        out.push_str(&item.id);
        if let Some(agent) = &item.assignee {
            out.push_str(", agent: ");
            out.push_str(agent);
        }
        if let Some(what) = item.needs_user.as_deref().filter(|_| item.status.is_open()) {
            out.push_str(", needs the user: ");
            out.push_str(what);
        }
        if let Some(first) = waits_for(todos, item) {
            out.push_str(", after: ");
            out.push_str(&first.id);
        }
        if let Some(busy) = sharing_paths(todos, item) {
            out.push_str(", shares paths with: ");
            out.push_str(&busy.id);
        }
        out.push_str(")\n");
    }
    out
}

/// The `todo_write` tool.
pub struct TodoWriteTool;

#[async_trait]
impl Tool for TodoWriteTool {
    fn name(&self) -> &str {
        TODO_WRITE_TOOL_NAME
    }

    fn definition(&self) -> ToolDefinition {
        ToolDefinition {
            name: TODO_WRITE_TOOL_NAME.into(),
            description: "Create or update your todo list for the current task. Use it for \
                any task with three or more steps: write the plan up front, keep exactly one \
                item in_progress, and mark items completed as soon as they are done. With \
                merge=true only the listed ids change; otherwise the list is replaced. The \
                user sees this list, and you are expected to keep working until every item \
                is completed or cancelled. Set needs_user only on an item nothing but the \
                user can move, and after on one that can only start once another is done; \
                keep working on the rest. Give an item handed to another agent the paths it \
                changes: it waits while an item in progress changes any of them, so two \
                agents never work on the same files."
                .into(),
            input_schema: serde_json::json!({
                "type": "object",
                "properties": {
                    "todos": {
                        "type": "array",
                        "items": {
                            "type": "object",
                            "properties": {
                                "id": {"type": "string", "description": "Stable id, e.g. \"1\" or \"add-tests\""},
                                "content": {"type": "string", "description": "What needs doing. Required for new items."},
                                "status": {
                                    "type": "string",
                                    "enum": ["pending", "in_progress", "completed", "cancelled"]
                                },
                                "needs_user": {
                                    "type": "string",
                                    "description": "Only for an item nothing but the user can move (a credential or sign-in nobody has, money they haven't agreed to spend, accepting lost work, an action on their own computer): what they must do. \"\" clears it."
                                },
                                "after": {
                                    "type": "string",
                                    "description": "Id of the item this one can only start after; it waits while that one is open. \"\" clears it."
                                },
                                "paths": {
                                    "type": "array",
                                    "items": {"type": "string"},
                                    "description": "Files or folders inside the project this item changes, e.g. \"crates/server/**\" or \"src/app.rs\". It waits while an item in progress changes any of them. [] clears them."
                                }
                            },
                            "required": ["id"]
                        }
                    },
                    "merge": {
                        "type": "boolean",
                        "description": "true: update listed ids and append new ones. false (default): replace the whole list."
                    }
                },
                "required": ["todos"]
            }),
            cache_control: None,
            eager_input_streaming: None,
        }
    }

    async fn execute(
        &self,
        _ctx: &ToolContext,
        args: serde_json::Value,
    ) -> Result<ToolResult, ToolError> {
        validate_todo_write(&args).map_err(ToolError::InvalidArguments)?;
        Ok(ToolResult::success(
            TODO_WRITE_TOOL_NAME,
            "Todo list updated. Continue with the in_progress item.",
        ))
    }
}

#[cfg(test)]
mod tests;
