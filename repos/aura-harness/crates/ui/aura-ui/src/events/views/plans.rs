//! Plans the agent wrote and the tasks agents work on.
//!
//! # How a plan's progress reads
//!
//! A plan's count is its closed steps out of all of them, `8/12`. While
//! the step under way has finished sub-work (todo items of the member's
//! own and helper tasks it handed out, followed by the hub), the share
//! of **that step** done follows it: `8/12 · 50%` reads 8 steps done and
//! the ninth half done ([`StepShare`], [`progress_label`]). A step with
//! no finished sub-work reads `8/12` alone. The share is never 0 or 100:
//! only the step closing moves the count on. Every place that draws a
//! plan's count (the plan bar over the to-do drawer, the TASKS panel's
//! plan header, the SWARM row) draws this label, in the terminal UI and
//! the desktop app alike.

use crate::events::TodoView;
use serde::{Deserialize, Serialize};

/// A plan the agent wrote, as the todo list above the input shows it.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct PlanView {
    /// Workspace-relative path of the plan file
    pub path: String,
    /// Plan title
    pub name: String,
    /// Steps, in order
    pub todos: Vec<TodoView>,
    /// When its file last changed, in ms since the epoch; `None` when
    /// not known, as for a plan read on a cloud agent's machine
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub changed_ms: Option<u64>,
    /// Where the software factory stands with it (`Planning`, `Building`,
    /// `Shipping`), while it builds the agent's work on its own; `None`
    /// for a plan the user builds
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub stage: Option<String>,
    /// How far the step under way is, from its finished sub-work; `None`
    /// while it has none
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub step: Option<StepShare>,
}

/// How far the step under way of a plan is, from the sub-work of it
/// that finished.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct StepShare {
    /// Its place among the plan's steps, from 1
    pub step: usize,
    /// How much of it is done, from 1 to 99: it reaches 100 only as the
    /// step closes, which moves the count on instead
    pub percent: u8,
}

/// A plan's count as it is drawn: `closed/total`, then the share of the
/// step under way, if it has one (`8/12 · 50%`). See the module docs.
#[must_use]
pub fn progress_label(closed: usize, total: usize, step: Option<StepShare>) -> String {
    match step {
        Some(share) if closed < total => format!("{closed}/{total} · {}%", share.percent),
        _ => format!("{closed}/{total}"),
    }
}

impl PlanView {
    /// `(closed, total)` todo counts.
    #[must_use]
    pub fn progress(&self) -> (usize, usize) {
        let closed = self.todos.iter().filter(|t| t.state.is_closed()).count();
        (closed, self.todos.len())
    }

    /// The count as it is drawn ([`progress_label`]).
    #[must_use]
    pub fn progress_label(&self) -> String {
        let (closed, total) = self.progress();
        progress_label(closed, total, self.step)
    }

    /// Whether some todo is still pending or in progress.
    #[must_use]
    pub fn has_open_todos(&self) -> bool {
        self.todos.iter().any(|t| !t.state.is_closed())
    }
}

/// Where a task stands.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum TaskState {
    /// An agent is working on it
    #[default]
    Running,
    /// Stopped with work left: the turn ended or the app closed first
    Open,
    /// Done, with evidence: every item proved ([`TodoView::is_done`]), or
    /// a spawned agent's work it reported finished
    Completed,
    /// The agent failed at it
    Failed,
    /// Stopped by the user
    Cancelled,
    /// No longer tracked and not claimed done: its turn ended, a later
    /// message or the startup cleanup settled it, with nothing to prove
    /// it done
    Closed,
}

impl TaskState {
    /// Done, failed, stopped or closed: no agent will move it on.
    #[must_use]
    pub const fn is_closed(self) -> bool {
        matches!(
            self,
            Self::Completed | Self::Failed | Self::Cancelled | Self::Closed
        )
    }
}

/// A piece of work an agent did or is doing: a user's request, or what
/// an agent handed to another with `task`.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct TaskView {
    /// Task id, the name of its file under `.aura/tasks`
    pub id: String,
    /// What was asked, first line
    pub title: String,
    pub state: TaskState,
    /// Hex id and name of the agent doing it
    pub agent_id: String,
    pub agent_name: String,
    /// Kind of agent it was handed to, for a spawned task
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub assignee: Option<String>,
    /// Id of the task this one is part of
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub parent: Option<String>,
    /// Workspace-relative path of the plan it works on, and that plan's
    /// todo it does
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub plan: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub plan_todo: Option<String>,
    /// The request that builds its plan (`/build` or "implement"); the
    /// plan's header in the TASKS tab stands for it.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub builds: bool,
    /// Initial approach for a new task without a linked plan or recorded checklist.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub initial_plan: Option<String>,
    /// When the current completed run finished, if directly observed.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub completed_ms: Option<u64>,
    /// What the agent has done and has left to do
    #[serde(default)]
    pub items: Vec<TodoView>,
    /// What the agent said it did, once it is done
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub summary: Option<String>,
    /// When it last moved on, in ms since the epoch
    pub updated_ms: u64,
}

fn completion_age(then: u64, now: u64) -> String {
    let minutes = now.saturating_sub(then) / 60_000;
    let (n, unit) = match minutes {
        0 => return "just now".to_owned(),
        1..60 => (minutes, "minute"),
        60..1440 => (minutes / 60, "hour"),
        _ => (minutes / 1440, "day"),
    };
    let plural = if n == 1 { "" } else { "s" };
    format!("{n} {unit}{plural} ago")
}

impl TaskView {
    /// One line of plan context; a recorded link or checklist supersedes the
    /// initial approach. An unresolved link still identifies the plan by path.
    #[must_use]
    pub fn plan_text(&self, plans: &[PlanView]) -> String {
        fn nonblank(text: &str) -> Option<&str> {
            text.lines().map(str::trim).find(|line| !line.is_empty())
        }
        let context = self
            .plan
            .as_deref()
            .and_then(nonblank)
            .map(|path| {
                plans
                    .iter()
                    .find(|plan| plan.path == path)
                    .and_then(|plan| nonblank(&plan.name))
                    .unwrap_or(path)
            })
            .or_else(|| self.items.iter().find_map(|item| nonblank(&item.content)))
            .or_else(|| self.initial_plan.as_deref().and_then(nonblank));
        context.map_or_else(
            || "No plan recorded".to_string(),
            |text| format!("Plan: {text}"),
        )
    }

    /// Relative age for a completed run whose finish was observed.
    #[must_use]
    pub fn completion_age(&self, now: u64) -> Option<String> {
        self.completed_ms
            .filter(|_| self.state == TaskState::Completed)
            .map(|then| completion_age(then, now))
    }

    /// `(closed, total)` item counts.
    #[must_use]
    pub fn progress(&self) -> (usize, usize) {
        let closed = self.items.iter().filter(|t| t.state.is_closed()).count();
        (closed, self.items.len())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_label_is_the_count_then_the_share_of_the_step_under_way() {
        let half = StepShare {
            step: 9,
            percent: 50,
        };
        let cases = [
            ((8, 12, None), "8/12"),
            ((8, 12, Some(half)), "8/12 · 50%"),
            ((12, 12, Some(half)), "12/12"),
            ((0, 0, None), "0/0"),
        ];
        for ((closed, total, step), want) in cases {
            assert_eq!(progress_label(closed, total, step), want);
        }
    }

    #[test]
    fn legacy_completion_does_not_invent_a_time_or_plan() {
        let task: TaskView = serde_json::from_value(serde_json::json!({
            "id": "legacy", "title": "Review", "state": "completed",
            "agent_id": "1", "agent_name": "worker", "updated_ms": 9999
        }))
        .expect("legacy task parses");
        assert_eq!(
            (task.completed_ms, task.initial_plan.as_deref()),
            (None, None)
        );
        let encoded = serde_json::to_value(task).expect("task serializes");
        assert!(encoded.get("completed_ms").is_none());
        assert!(encoded.get("initial_plan").is_none());
    }

    #[test]
    fn a_plan_without_a_share_parses_and_writes_none() {
        let view: PlanView =
            serde_json::from_str(r#"{"path":"p","name":"n","todos":[]}"#).expect("parses");
        assert_eq!(view.step, None);
        let text = serde_json::to_string(&view).expect("writes");
        assert!(!text.contains("step"), "{text}");
    }
}
