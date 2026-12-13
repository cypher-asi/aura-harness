//! What the chat shows about an agent's work: todos, jobs, queue, context
//! and instruction files.

#[cfg(doc)]
use crate::events::PlanView;
pub use aura_core_types::TodoProof;
use serde::{Deserialize, Serialize};

/// Status of a todo item.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum TodoState {
    /// Not started
    #[default]
    Pending,
    /// Being worked on
    InProgress,
    /// Marked done by its agent; [`TodoView::is_done`] says whether that
    /// is proved
    Completed,
    /// Dropped on purpose
    Cancelled,
    /// No longer tracked and not claimed done: it was still open when its
    /// task was settled (a later request superseded it, or the startup
    /// cleanup settled it)
    Closed,
}

impl TodoState {
    /// Done, dropped or closed: nothing left to do.
    #[must_use]
    pub const fn is_closed(self) -> bool {
        matches!(self, Self::Completed | Self::Cancelled | Self::Closed)
    }
}

/// One item of an agent's todo list, or a step of a [`PlanView`].
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct TodoView {
    /// Its id on its agent's list, which an edit by hand names; `None`
    /// where none is known (a plan's step), and such an item can't be
    /// edited
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub id: Option<String>,
    /// What needs doing
    pub content: String,
    /// Where it stands
    pub state: TodoState,
    /// The agent it was given to
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub assignee: Option<String>,
    /// Id of the task doing it, for a plan's todo
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub task: Option<String>,
    /// What shows it was really done ([`TodoProof`]); none for one its
    /// agent only marked completed
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub proof: Option<TodoProof>,
    /// Pending, and nothing holds it back: no item it comes after is
    /// open and none in progress changes its paths. Set only in a list
    /// that orders its items (one names what it comes after or its
    /// paths), where such an item could start beside the work under way.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub ready: bool,
    /// Open prerequisite or conflicting work holding this item back.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub blocked_by: Option<String>,
}

/// What follows an open item's text while only the user can move it,
/// before what they must do.
const NEEDS_YOU: &str = " (needs you: ";

impl TodoView {
    /// Done, with evidence: completed and proved by a landed queue entry
    /// or a report of work that needed no code. Any other closed item is
    /// only closed: no longer tracked, not claimed done.
    #[must_use]
    pub fn is_done(&self) -> bool {
        self.state == TodoState::Completed
            && self.proof.as_ref().is_some_and(TodoProof::is_verified)
    }

    /// The text an open item waiting on the user shows: its `content`,
    /// then `what` only the user can do for it. [`Self::waits_on_user`]
    /// reads it back.
    #[must_use]
    pub fn needs_you_content(content: &str, what: &str) -> String {
        format!("{content}{NEEDS_YOU}{what})")
    }

    /// Its own text, without what only the user can do for it
    /// ([`Self::needs_you_content`]): what an edit starts from.
    #[must_use]
    pub fn own_content(&self) -> &str {
        self.content
            .rfind(NEEDS_YOU)
            .filter(|_| self.content.ends_with(')'))
            .and_then(|at| self.content.get(..at))
            .unwrap_or(&self.content)
    }

    /// Whether the item is still open and waits on the user, its text
    /// made by [`Self::needs_you_content`].
    #[must_use]
    pub fn waits_on_user(&self) -> bool {
        !self.state.is_closed() && self.content.contains(NEEDS_YOU)
    }

    /// The status label shown instead of ordinary progress while the user is needed.
    #[must_use]
    pub fn user_wait_label(&self) -> Option<&'static str> {
        self.waits_on_user().then_some("Waiting on user")
    }

    /// The slug of the channel the user moved the item to, when its text
    /// says so ([`crate::events::moved_content`]); such an item is closed
    /// here and done there.
    #[must_use]
    pub fn moved_to(&self) -> Option<&str> {
        crate::events::moved_slug(&self.content)
    }
}

/// A background job an agent started.
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct JobView {
    /// Job id the agent uses, e.g. `job-1`
    pub id: String,
    /// The command line
    pub command: String,
    /// Whether it is still running
    pub running: bool,
}

/// One message or command waiting in an agent's queue.
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct QueuedItemView {
    /// Id of the entry, stable while it waits; events naming the entry
    /// use it
    pub id: u64,
    /// The message as typed, or a label for other work (`/compact`,
    /// `! cmd`, `/build path`)
    pub text: String,
    /// Whether the entry is a message whose text the user may edit
    pub editable: bool,
    /// Whether it waits ahead of the entries that aren't: the user's own
    /// work, and messages their senders marked urgent
    pub urgent: bool,
}

/// Estimated make-up of an agent's context.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct ContextView {
    /// System prompt
    pub system_tokens: u64,
    /// Tool definitions (built-in and plugin tools)
    pub tools_tokens: u64,
    /// Tool definitions of MCP servers
    pub mcp_tokens: u64,
    /// The subagents the agent may start, as its prompt lists them
    pub subagents_tokens: u64,
    /// Skills
    pub skills_tokens: u64,
    /// The agent's memory list
    pub memory_tokens: u64,
    /// The conversation so far
    pub conversation_tokens: u64,
    /// Everything together
    pub total_tokens: u64,
    /// Context window of the model, when known
    pub limit_tokens: Option<u64>,
}

/// A project instruction file (`AGENTS.md`, `CLAUDE.md`, a Cursor rule)
/// and how the agent's system prompt uses it.
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct InstructionFileView {
    /// Where it is, with the home directory shortened to `~`
    pub path: String,
    /// Bytes of it in the system prompt
    pub bytes: usize,
    /// Globs a scoped rule applies to
    pub globs: Option<String>,
    /// How it is used
    pub status: InstructionStatus,
}

/// How the system prompt uses an instruction file.
#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub enum InstructionStatus {
    /// Included whole
    Included,
    /// Only its start is included; the whole file has this many bytes
    Truncated(usize),
    /// Listed for the agent to read when its description matches the work
    OnRequest,
    /// Left out because the size limit was reached
    Omitted,
}

#[cfg(test)]
mod tests {
    use super::*;

    fn item(content: String, state: TodoState) -> TodoView {
        TodoView {
            id: None,
            content,
            state,
            assignee: None,
            task: None,
            blocked_by: None,
            ready: false,
            proof: None,
        }
    }

    #[test]
    fn an_open_item_needing_the_user_reads_so_and_a_closed_one_does_not() {
        let content = TodoView::needs_you_content("Ship it", "approve the spend");
        assert_eq!(content, "Ship it (needs you: approve the spend)");
        for (state, waits) in [
            (TodoState::Pending, true),
            (TodoState::InProgress, true),
            (TodoState::Completed, false),
            (TodoState::Cancelled, false),
            (TodoState::Closed, false),
        ] {
            assert_eq!(
                item(content.clone(), state).waits_on_user(),
                waits,
                "{state:?}"
            );
        }
        assert!(!item("Ship it".to_owned(), TodoState::Pending).waits_on_user());
    }

    #[test]
    fn own_content_leaves_out_what_the_user_must_do() {
        let content = TodoView::needs_you_content("Ship it", "approve the spend");
        assert_eq!(item(content, TodoState::Pending).own_content(), "Ship it");
        let plain = item("Fix (the) parser".to_owned(), TodoState::Pending);
        assert_eq!(plain.own_content(), "Fix (the) parser");
    }
}
