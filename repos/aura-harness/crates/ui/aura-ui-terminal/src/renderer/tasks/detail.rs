//! The last row of each TASKS item, as on MEMBERS: its detail under its
//! title, in the list's second tier on the same fill, saying who works on
//! it and how it stands.
//!
//! ```text
//!  ▾  Fix the footer                              ✓ 3/3
//!  ◐  Update the links in the footer and the
//!     sitemap they point at
//!     FEN6 · working
//!    ●  Update the links in the footer and the
//!       sitemap they point at
//!       RUS200 · done · 2 minutes ago
//!       Plan: Verify each link
//! ```

use crate::app::tasks::{TaskList, TaskRow};
use crate::components::TaskMark;
use crate::events::{TaskState, TaskView, TodoView};

/// Now, in Unix milliseconds, for how long ago an item moved on.
pub(super) fn now_ms() -> u64 {
    u64::try_from(chrono::Utc::now().timestamp_millis()).unwrap_or(0)
}

/// What `row`'s detail says, if it has one.
pub(super) fn detail_text(list: &TaskList, row: TaskRow, now: u64) -> Option<String> {
    match row {
        TaskRow::Day { .. } | TaskRow::Plan { .. } | TaskRow::Round { .. } => None,
        TaskRow::Task { task, stale, .. } => list
            .tasks()
            .get(task)
            .map(|task| task_detail(task, stale, now)),
        TaskRow::Todo { plan, todo, .. } => list
            .plans()
            .get(plan)
            .and_then(|plan| plan.todos.get(todo))
            .map(todo_detail),
        TaskRow::Item { task, item, .. } => list.item(task, item).map(todo_detail),
    }
}

/// `RUS200 · working`, `failed: why`, or who did it and how it ended.
fn task_detail(task: &TaskView, stale: bool, now: u64) -> String {
    let state = match (task.state, task.completion_age(now)) {
        (TaskState::Completed, Some(age)) => format!("done · {age}"),
        (TaskState::Failed, _) if stale => "failed, done by a newer task".to_string(),
        (TaskState::Failed, _) => match task.summary.as_deref().and_then(|s| s.lines().next()) {
            Some(why) => format!("failed: {why}"),
            None => "failed".to_string(),
        },
        (state, _) => TaskMark::of_task(state, stale).word().to_string(),
    };
    with_agent(task.assignee.as_deref(), &state)
}

/// `FEN6 · working`, `pending`, `done` or `cancelled`.
fn todo_detail(todo: &TodoView) -> String {
    let status = todo
        .user_wait_label()
        .unwrap_or_else(|| TaskMark::of_todo(todo).word());
    with_agent(todo.assignee.as_deref(), status)
}

fn with_agent(agent: Option<&str>, state: &str) -> String {
    match agent.filter(|agent| !agent.is_empty()) {
        Some(agent) => format!("{agent} · {state}"),
        None => state.to_string(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn done_age_is_observed_completion_not_last_edit() {
        let now = 3_000_000;
        let mut task = TaskView {
            state: TaskState::Completed,
            assignee: Some("coder".into()),
            completed_ms: Some(now - 2_700_000),
            updated_ms: now,
            ..TaskView::default()
        };
        assert_eq!(
            task_detail(&task, false, now),
            "coder · done · 45 minutes ago"
        );
        task.state = TaskState::Running;
        assert_eq!(task_detail(&task, false, now), "coder · working");
        task.state = TaskState::Completed;
        task.completed_ms = None;
        assert_eq!(task_detail(&task, false, now), "coder · done");
    }
}
