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
use crate::events::{PlanView, TaskState, TaskView, TodoView};

/// One line of plan context; a recorded link or checklist supersedes the
/// initial approach. An unresolved link still identifies the plan by path.
pub(super) fn plan_text(task: &TaskView, plans: &[PlanView]) -> String {
    fn nonblank(text: &str) -> Option<&str> {
        text.lines().map(str::trim).find(|line| !line.is_empty())
    }
    let context = task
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
        .or_else(|| task.items.iter().find_map(|item| nonblank(&item.content)))
        .or_else(|| task.initial_plan.as_deref().and_then(nonblank));
    context.map_or_else(
        || "No plan recorded".to_string(),
        |text| format!("Plan: {text}"),
    )
}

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
    let state = match (task.state, task.completed_ms) {
        (TaskState::Completed, Some(then)) => format!("done · {}", completion_age(then, now)),
        (TaskState::Failed, _) if stale => "failed, done by a newer task".to_string(),
        (TaskState::Failed, _) => match task.summary.as_deref().and_then(|s| s.lines().next()) {
            Some(why) => format!("failed: {why}"),
            None => "failed".to_string(),
        },
        (state, _) => TaskMark::of_task(state, stale).word().to_string(),
    };
    with_agent(task.assignee.as_deref(), &state)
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
