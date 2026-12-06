//! What the card of a channel member says: who it is, the task it works
//! on, its todos with their states, how much waits in its queue, and the
//! facts of its session and workspace ([`MemberCard::facts`]), as one
//! model any front end draws the same way.
//!
//! The app fills [`MemberTaskView`] on a member's row
//! ([`AgentSummary::task`]); the front end adds the todos and the queue
//! it keeps for each agent and builds a [`MemberCard`], with what the
//! member's session used ([`MemberUsage`], [`MemberCard::with_usage`]):
//!
//! ```text
//! RUS433 rust-engineer
//!
//! Member hover card
//! Hovering a member's name in the
//! Members panel shows a card…
//!
//! Todos · 1 of 3 done
//! ✓  Read the channel card
//! ◐  Draw the member card
//! ☐  Ship it
//!
//! 2 messages queued
//!
//! Model    claude-opus-4-1
//! Tokens   12.4k in · 3.1k out
//! Cache    1.2M read · 84.0k write
//! Cost     $1.24
//! Session  1h 12m
//! Machine  €0.4210 · €0.0510/h
//! Repo     cypher-asi/aura-harness
//! Branch   aura/member-card
//! ```
//!
//! The terminal draws it in `renderer::member_card`; the desktop shows
//! those cells, setting the prose (the task's title, its description and
//! the todos' text) in the proportional content face and the rest (who,
//! the meta lines and the facts) in the monospace terminal face. The
//! title is shown whole, wrapped onto as many rows as it takes.

use crate::events::{AgentSummary, TodoState, TodoView};
use crate::host::MachineCostView;
use crate::workspace::WorkspaceView;
use serde::{Deserialize, Serialize};

mod usage;
pub use usage::{MemberFact, MemberUsage, FACT_LABEL_COLUMNS, NOT_PRICED, NO_CALLS, NO_WORKSPACE};

/// The task a member works on, or the last one it finished: what it was
/// handed.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct MemberTaskView {
    /// What it is about, one line
    #[serde(default)]
    pub title: String,
    /// What was asked, cut short by the app
    #[serde(default)]
    pub description: String,
    /// The member reported it finished and owes nothing on it: the row
    /// and the card keep it, marked [`DONE_MARK`], until new work comes
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub done: bool,
}

/// What goes before the title of a task its member finished, on its row
/// and on its card.
pub const DONE_MARK: &str = "✓";

/// Most todos a card lists; the rest are counted ([`MemberCard::hidden_todos`]).
pub const MAX_TODOS: usize = 8;

/// What a card says in place of a task when the member has none.
pub const NO_TASK: &str = "No task";

/// What a card says in place of todos when the member has none.
pub const NO_TODOS: &str = "No todos";

/// What a card of `member` shows, in the order drawn.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MemberCard {
    /// Its code, drawn muted before `who`
    pub code: Option<String>,
    /// The permanent agent it is an instance of, else its name
    pub who: String,
    /// The task it works on, when it has one
    pub task: Option<MemberTaskView>,
    /// The first [`MAX_TODOS`] of its todos
    pub todos: Vec<TodoView>,
    /// Todos left out past [`MAX_TODOS`]
    pub hidden_todos: usize,
    /// `(done, total)` over its todos that weren't cancelled
    pub progress: (usize, usize),
    /// Messages and commands waiting in its queue
    pub queued: usize,
    /// What its session used, when it made a model call the UI knows of
    pub usage: Option<MemberUsage>,
    /// Its repo and branch, from its row
    pub workspace: Option<WorkspaceView>,
    /// What its cloud machine cost, when it is the agent placed on one
    pub machine: Option<MachineCostView>,
    /// Whether that machine is asleep
    pub asleep: bool,
}

impl MemberCard {
    /// The card of `member`, whose todo list is `todos` and whose queue
    /// holds `queued` entries. Its task's title is the one the member's
    /// row shows ([`shown_title`]); a member with no task handed to it
    /// shows its title or subtask, with no description.
    #[must_use]
    pub fn new(member: &AgentSummary, todos: &[TodoView], queued: usize) -> Self {
        let who = member
            .definition
            .as_deref()
            .filter(|definition| !definition.trim().is_empty())
            .unwrap_or(&member.name)
            .to_owned();
        Self {
            code: member.code.clone().filter(|code| !code.trim().is_empty()),
            who,
            task: task_of(member),
            todos: todos.iter().take(MAX_TODOS).cloned().collect(),
            hidden_todos: todos.len().saturating_sub(MAX_TODOS),
            progress: progress(todos),
            queued,
            usage: None,
            workspace: member.workspace.clone(),
            machine: None,
            asleep: false,
        }
    }

    /// The card with what the member's cloud machine cost, and whether
    /// it is `asleep`; `None` for a member placed on no machine.
    #[must_use]
    pub fn with_machine(self, machine: Option<MachineCostView>, asleep: bool) -> Self {
        Self {
            machine,
            asleep,
            ..self
        }
    }

    /// The card with what the member's session used; `None` when it made
    /// no model call the UI knows of.
    #[must_use]
    pub fn with_usage(self, usage: Option<MemberUsage>) -> Self {
        Self { usage, ..self }
    }

    /// `Todos · 2 of 5 done`, or [`NO_TODOS`] for an empty list.
    #[must_use]
    pub fn todos_heading(&self) -> String {
        if self.todos.is_empty() {
            return NO_TODOS.to_owned();
        }
        let (done, total) = self.progress;
        format!("Todos · {done} of {total} done")
    }

    /// How much waits in its queue ([`queued_text`]).
    #[must_use]
    pub fn queued_text(&self) -> String {
        queued_text(self.queued)
    }
}

/// `Nothing queued`, `1 message queued`, `3 messages queued`.
#[must_use]
pub fn queued_text(queued: usize) -> String {
    match queued {
        0 => "Nothing queued".to_owned(),
        1 => "1 message queued".to_owned(),
        n => format!("{n} messages queued"),
    }
}

/// The title of the task `member` works on or last finished, and whether
/// it finished it, as its row and its card both show it: the title of the
/// task handed to it, else its own title, else the subtask it was spawned
/// for. `None` when it has none of them.
#[must_use]
pub fn shown_title(member: &AgentSummary) -> Option<(&str, bool)> {
    let handed = handed_task(member);
    let done = handed.is_some_and(|task| task.done);
    let title = handed
        .map(|task| task.title.trim())
        .filter(|title| !title.is_empty())
        .or_else(|| own_title(member))?;
    Some((title, done))
}

/// [`shown_title`] as the row writes it: `✓ Footer` once done, else
/// `Footer`.
#[must_use]
pub fn shown_label(member: &AgentSummary) -> Option<String> {
    shown_title(member).map(|(title, done)| {
        if done {
            format!("{DONE_MARK} {title}")
        } else {
            title.to_owned()
        }
    })
}

/// The task handed to `member`, when it says anything.
fn handed_task(member: &AgentSummary) -> Option<&MemberTaskView> {
    member
        .task
        .as_ref()
        .filter(|task| !task.title.trim().is_empty() || !task.description.trim().is_empty())
}

/// What `member`'s row says it works on without a task handed to it: its
/// title, else its subtask.
fn own_title(member: &AgentSummary) -> Option<&str> {
    (member.title.as_deref())
        .or(member.subtitle.as_deref())
        .map(str::trim)
        .filter(|title| !title.is_empty())
}

/// The task the card of `member` shows: its title as the row shows it
/// ([`shown_title`]), with what the task handed to it asked. A member
/// with neither has none.
fn task_of(member: &AgentSummary) -> Option<MemberTaskView> {
    let handed = handed_task(member);
    let shown = shown_title(member);
    if handed.is_none() && shown.is_none() {
        return None;
    }
    Some(MemberTaskView {
        title: shown.map_or_else(String::new, |(title, _)| title.to_owned()),
        description: handed.map_or_else(String::new, |task| task.description.clone()),
        done: shown.map_or_else(|| handed.is_some_and(|task| task.done), |(_, done)| done),
    })
}

/// `(done, total)` over the todos that weren't cancelled.
fn progress(todos: &[TodoView]) -> (usize, usize) {
    let live = todos.iter().filter(|t| t.state != TodoState::Cancelled);
    let total = live.clone().count();
    let done = live.filter(|t| t.state == TodoState::Completed).count();
    (done, total)
}

#[cfg(test)]
mod tests;
