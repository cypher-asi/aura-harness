//! The `<open_todos>` block of a coordinator's turn: its open todos, each
//! with who is on it, so one that nobody is on stands out.

use super::model_context::flat;
use super::prompt::code_or_name;
use crate::event_loop::subagents::{lock, AgentHub};
use aura_core_types::AgentId;
use aura_exec_tools::todo::{sharing_paths, waits_for, TodoItem};
use std::collections::HashMap;
use std::fmt::Write as _;

/// How the block marks a todo nobody is on.
pub(crate) const NOBODY_ON_IT: &str = "nobody on it";

/// The open todos, for the current turn's preamble. Each line ends with
/// who is on it: the member `on_it` names for it, what only the user can
/// do, the todo it comes after, the todo in progress that changes the
/// same paths, or [`NOBODY_ON_IT`]. Closed items are
/// left out. `None` when nothing is open, so a finished list adds no
/// bytes. The next turn strips the stored copy
/// ([`super::prepare_model_context`]).
pub(crate) fn open_todos_block(
    todos: &[TodoItem],
    on_it: &HashMap<String, String>,
) -> Option<String> {
    let mut lines = String::new();
    for todo in todos.iter().filter(|todo| todo.status.is_open()) {
        let _ = writeln!(
            lines,
            "- {} {}: {} ({})",
            todo.status.checkbox(),
            todo.id,
            flat(&todo.content),
            mark(todos, todo, on_it)
        );
    }
    (!lines.is_empty()).then(|| format!("<open_todos>\n{lines}</open_todos>"))
}

/// Who is on `todo`, one of `todos`, as its line ends.
fn mark(todos: &[TodoItem], todo: &TodoItem, on_it: &HashMap<String, String>) -> String {
    if let Some(member) = on_it.get(&todo.id) {
        format!("{member} on it")
    } else if let Some(what) = &todo.needs_user {
        format!("needs the user: {}", flat(what))
    } else if let Some(first) = waits_for(todos, todo) {
        format!("after {}", first.id)
    } else if let Some(busy) = sharing_paths(todos, todo) {
        format!("waits: {} changes the same paths", busy.id)
    } else {
        NOBODY_ON_IT.to_string()
    }
}

/// The code of the member on each todo of `coordinator`: the one that owes
/// it a report for that todo.
pub(crate) fn members_on_todos(hub: &AgentHub, coordinator: AgentId) -> HashMap<String, String> {
    let owed = hub.inbox.owed_todos(coordinator);
    let registry = lock(&hub.registry);
    owed.into_iter()
        .map(|(todo, member)| (todo, code_or_name(&registry, member)))
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use aura_exec_tools::todo::TodoStatus;

    fn item(id: &str, content: &str, status: TodoStatus) -> TodoItem {
        TodoItem {
            id: id.to_string(),
            content: content.to_string(),
            status,
            assignee: None,
            proof: None,
            needs_user: None,
            after: None,
            paths: Vec::new(),
        }
    }

    #[test]
    fn open_todos_are_the_ones_still_to_do() {
        let todos = vec![
            item("1", "Ship the footer", TodoStatus::InProgress),
            item("2", "Write the tests", TodoStatus::Pending),
            item("3", "Old work", TodoStatus::Completed),
        ];
        let block = open_todos_block(&todos, &HashMap::new()).unwrap();
        assert!(block.starts_with("<open_todos>\n"), "{block}");
        assert!(block.contains("[~] 1: Ship the footer"), "{block}");
        assert!(block.contains("[ ] 2: Write the tests"), "{block}");
        assert!(!block.contains("Old work"), "{block}");
        assert!(open_todos_block(&todos[2..], &HashMap::new()).is_none());
    }

    #[test]
    fn each_open_todo_says_who_is_on_it() {
        let todos = vec![
            item(
                "render",
                "Build the Render integration",
                TodoStatus::InProgress,
            ),
            item("wgpu", "Build the wgpu chat panel", TodoStatus::Pending),
            TodoItem {
                needs_user: Some("rebuild and\nrestart the hub".into()),
                ..item("hub", "Restart the local hub", TodoStatus::Pending)
            },
            TodoItem {
                after: Some("wgpu".into()),
                ..item(
                    "uploads",
                    "Wire uploads into the panel",
                    TodoStatus::Pending,
                )
            },
        ];
        let on_it = HashMap::from([("render".to_string(), "RUS232".to_string())]);
        let block = open_todos_block(&todos, &on_it).unwrap();
        assert!(
            block.contains("[~] render: Build the Render integration (RUS232 on it)\n"),
            "{block}"
        );
        assert!(
            block.contains("[ ] wgpu: Build the wgpu chat panel (nobody on it)\n"),
            "{block}"
        );
        assert!(
            block.contains(
                "[ ] hub: Restart the local hub (needs the user: rebuild and restart the hub)\n"
            ),
            "{block}"
        );
        assert!(
            block.contains("[ ] uploads: Wire uploads into the panel (after wgpu)\n"),
            "{block}"
        );
    }

    #[test]
    fn a_todo_on_the_same_paths_as_one_in_progress_waits_for_it() {
        let todos = vec![
            TodoItem {
                paths: vec!["crates/server/**".into()],
                ..item("routes", "Add the routes", TodoStatus::InProgress)
            },
            TodoItem {
                paths: vec!["crates/server/src/auth.rs".into()],
                ..item("auth", "Add auth", TodoStatus::Pending)
            },
        ];
        let block = open_todos_block(&todos, &HashMap::new()).unwrap();
        assert!(
            block.contains("[ ] auth: Add auth (waits: routes changes the same paths)\n"),
            "{block}"
        );
    }
}
