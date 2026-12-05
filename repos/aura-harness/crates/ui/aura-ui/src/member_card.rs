//! What the card of a channel member says: who it is, the task it works
//! on, its todos with their states and how much waits in its queue, as
//! one model any front end draws the same way.
//!
//! The app fills [`MemberTaskView`] on a member's row
//! ([`AgentSummary::task`]); the front end adds the todos and the queue
//! it keeps for each agent and builds a [`MemberCard`]:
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
//! ```
//!
//! The terminal draws it in `renderer::member_card`; the desktop shows
//! those cells.

use crate::events::{AgentSummary, TodoState, TodoView};
use serde::{Deserialize, Serialize};

/// The task a member works on: what it was handed.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct MemberTaskView {
    /// What it is about, one line
    #[serde(default)]
    pub title: String,
    /// What was asked, cut short by the app
    #[serde(default)]
    pub description: String,
}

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
}

impl MemberCard {
    /// The card of `member`, whose todo list is `todos` and whose queue
    /// holds `queued` entries. A subagent with no task handed to it shows
    /// its subtask's name as its task, with no description.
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
        }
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

/// The task `member` works on: the one handed to it, else a subagent's
/// subtask. A task with neither title nor description is none.
fn task_of(member: &AgentSummary) -> Option<MemberTaskView> {
    let handed = member
        .task
        .clone()
        .filter(|task| !task.title.trim().is_empty() || !task.description.trim().is_empty());
    handed.or_else(|| {
        let subtask = member.subtitle.as_deref().map(str::trim);
        (member.depth > 0)
            .then_some(subtask)
            .flatten()
            .filter(|title| !title.is_empty())
            .map(|title| MemberTaskView {
                title: title.to_owned(),
                description: String::new(),
            })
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
mod tests {
    use super::*;

    fn todo(content: &str, state: TodoState) -> TodoView {
        TodoView {
            content: content.into(),
            state,
            assignee: None,
            task: None,
            proof: None,
            ready: false,
        }
    }

    fn member() -> AgentSummary {
        AgentSummary {
            id: "m1".into(),
            name: "rust-engineer #433".into(),
            code: Some("RUS433".into()),
            definition: Some("rust-engineer".into()),
            task: Some(MemberTaskView {
                title: "Member hover card".into(),
                description: "Hover a member's name".into(),
            }),
            ..AgentSummary::default()
        }
    }

    #[test]
    fn a_member_at_work_shows_its_task_todos_and_queue() {
        let todos = [
            todo("Read", TodoState::Completed),
            todo("Draw", TodoState::InProgress),
            todo("Drop", TodoState::Cancelled),
            todo("Ship", TodoState::Pending),
        ];
        let card = MemberCard::new(&member(), &todos, 2);
        assert_eq!(card.code.as_deref(), Some("RUS433"));
        assert_eq!(card.who, "rust-engineer");
        assert_eq!(card.task.as_ref().unwrap().title, "Member hover card");
        assert_eq!(card.todos.len(), 4);
        assert_eq!(card.todos_heading(), "Todos · 1 of 3 done");
        assert_eq!(card.queued_text(), "2 messages queued");
    }

    #[test]
    fn an_idle_member_has_empty_states() {
        let idle = AgentSummary {
            task: None,
            definition: None,
            code: None,
            ..member()
        };
        let card = MemberCard::new(&idle, &[], 0);
        assert_eq!(card.who, "rust-engineer #433");
        assert_eq!(card.task, None);
        assert_eq!(card.todos_heading(), NO_TODOS);
        assert_eq!(card.queued_text(), "Nothing queued");
        let blank = AgentSummary {
            task: Some(MemberTaskView::default()),
            ..member()
        };
        assert_eq!(MemberCard::new(&blank, &[], 0).task, None);
    }

    #[test]
    fn a_subagent_shows_its_subtask_and_long_lists_are_cut() {
        let sub = AgentSummary {
            task: None,
            depth: 1,
            subtitle: Some("Fix parser escapes".into()),
            ..member()
        };
        let todos: Vec<_> = (0..11)
            .map(|n| todo(&format!("t{n}"), TodoState::Pending))
            .collect();
        let card = MemberCard::new(&sub, &todos, 1);
        let task = card.task.unwrap();
        assert_eq!(task.title, "Fix parser escapes");
        assert!(task.description.is_empty());
        assert_eq!(card.todos.len(), MAX_TODOS);
        assert_eq!(card.hidden_todos, 3);
        assert_eq!(queued_text(1), "1 message queued");

        let top = AgentSummary { depth: 0, ..sub };
        assert_eq!(
            MemberCard::new(&top, &[], 0).task,
            None,
            "only a subagent's"
        );
    }

    #[test]
    fn a_task_round_trips_and_reads_when_fields_are_missing() {
        let task = member().task.unwrap();
        let json = serde_json::to_string(&task).unwrap();
        assert_eq!(serde_json::from_str::<MemberTaskView>(&json).unwrap(), task);
        let empty: MemberTaskView = serde_json::from_str("{}").unwrap();
        assert_eq!(empty, MemberTaskView::default());
        let row: AgentSummary =
            serde_json::from_str(r#"{"id":"a","name":"n","zns_id":"","is_active":false,"record_count":0,"last_active":""}"#)
                .unwrap();
        assert_eq!(row.task, None);
    }
}
