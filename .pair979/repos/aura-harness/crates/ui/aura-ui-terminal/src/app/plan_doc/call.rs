//! A plan read from the `create_plan` call that wrote it, for a plan
//! whose file this computer cannot read: a cloud agent's, or one still
//! being written. The call's arguments are what the file is made from, so
//! the document reads the same, though the to-dos stand as the call left
//! them.

use super::frontmatter::todo_state;
use super::parse::sanitize;
use super::{PlanDoc, PlanLayout, PlanOrigin, PlanTodo};
use serde_json::Value;
use std::path::PathBuf;

/// The title of a plan whose name has not arrived yet.
const UNNAMED: &str = "Plan";

impl PlanDoc {
    /// The plan `args`, a `create_plan` call's arguments as JSON whole or
    /// still streaming, describes.
    #[must_use]
    pub fn from_call(args: &str) -> Self {
        let args = aura_ui::format::parse_tool_args(args);
        let text = |key: &str| sanitize(args.get(key).and_then(Value::as_str).unwrap_or_default());
        let title = text("name")
            .split_whitespace()
            .collect::<Vec<_>>()
            .join(" ");
        let todos = call_todos(&args);
        Self {
            file: PathBuf::new(),
            path: String::new(),
            title: if title.is_empty() {
                UNNAMED.to_string()
            } else {
                title
            },
            overview: text("overview"),
            ids: todos
                .iter()
                .map(|(id, todo)| (id.clone(), todo.content.clone()))
                .collect(),
            todos: todos.into_iter().map(|(_, todo)| todo).collect(),
            origin: PlanOrigin::default(),
            body: text("plan"),
            focus: None,
            scroll_to_focus: false,
            layout: PlanLayout::default(),
            now: None,
        }
    }
}

/// The call's to-dos with their ids, in order; those with no words left
/// out.
fn call_todos(args: &Value) -> Vec<(String, PlanTodo)> {
    let Some(todos) = args.get("todos").and_then(Value::as_array) else {
        return Vec::new();
    };
    todos
        .iter()
        .filter_map(|todo| {
            let field = |key: &str| todo.get(key).and_then(Value::as_str).unwrap_or_default();
            let content = sanitize(field("content").trim());
            (!content.is_empty()).then(|| {
                let todo = PlanTodo {
                    state: todo_state(field("status")),
                    content,
                    assignee: None,
                };
                (field("id").to_string(), todo)
            })
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::events::TodoState;

    #[test]
    fn a_whole_call_reads_as_its_plan() {
        let args = r#"{"name":"Scale aura","overview":"Many agents.","plan":"Why it matters.",
            "todos":[{"id":"a","content":"Shard the store","status":"completed"},
                     {"id":"b","content":"Batch the hub"},{"id":"c","content":" "}]}"#;
        let doc = PlanDoc::from_call(args);
        assert_eq!(doc.title, "Scale aura");
        assert_eq!(doc.overview, "Many agents.");
        assert_eq!(doc.body, "Why it matters.");
        let states: Vec<TodoState> = doc.todos.iter().map(|todo| todo.state).collect();
        assert_eq!(states, [TodoState::Completed, TodoState::Pending]);
        assert_eq!(doc.progress(), (1, 2));
    }

    #[test]
    fn a_call_still_streaming_reads_as_far_as_it_has_come() {
        let doc = PlanDoc::from_call(r#"{"name":"Scale aura","overview":"Many ag"#);
        assert_eq!(doc.title, "Scale aura");
        assert_eq!(doc.overview, "");
        assert!(doc.todos.is_empty());
        assert_eq!(PlanDoc::from_call("{").title, "Plan");
    }
}
