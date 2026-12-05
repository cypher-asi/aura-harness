//! Write claims: what a queued subtask says, and the todo paths a `task`
//! call claims. Which claims wait on which is the engine's to test.

use super::super::write_claims::{queued_note, Scope, WriteClaims};
use super::support::*;
use super::*;
use aura_exec_tools::todo::{TodoItem, TodoStatus};

fn paths(paths: &[&str]) -> Scope {
    Scope::of(&paths.iter().map(ToString::to_string).collect::<Vec<_>>())
}

fn todo(id: &str, paths: &[&str]) -> TodoItem {
    TodoItem {
        id: id.to_string(),
        content: format!("do {id}"),
        status: TodoStatus::Pending,
        assignee: None,
        proof: None,
        needs_user: None,
        after: None,
        paths: paths.iter().map(ToString::to_string).collect(),
    }
}

#[test]
fn a_queued_subtask_names_who_it_waits_on_and_for_what() {
    let claims = WriteClaims::default();
    let ws = PathBuf::from("/work");
    let held = claims.queue(
        ws.clone(),
        (AgentId::generate(), "IMP1"),
        paths(&["crates/server/**"]),
    );
    assert!(held.take().is_ok());

    let main = claims.queue(
        ws.clone(),
        (AgentId::generate(), "IMP2"),
        paths(&["crates/server/src/main.rs"]),
    );
    assert_eq!(
        queued_note(&main.take().unwrap_err(), main.scope()),
        "Queued: IMP1 is editing some of the same files (crates/server/src/main.rs). \
         This agent starts when it finishes."
    );
    let whole = claims.queue(ws, (AgentId::generate(), "IMP3"), Scope::Whole);
    assert_eq!(
        queued_note(&whole.take().unwrap_err(), whole.scope()),
        "Queued: IMP1 is editing this workspace. This agent starts when it finishes."
    );
}

#[test]
fn a_task_claims_its_own_paths_else_its_todos() {
    let fixture = fixture("unused");
    let parent = lock(&fixture.hub.registry).active().agent_id();
    fixture.hub.note_todos(
        parent,
        &[todo("server", &["crates/server/**"]), todo("plain", &[])],
    );
    let mut request = request(parent, "implement", "do it");
    assert_eq!(fixture.hub.write_scope(&request), Scope::Whole);

    request.todo_id = Some("server".to_string());
    assert_eq!(
        fixture.hub.write_scope(&request),
        paths(&["crates/server/**"])
    );
    request.todo_id = Some("plain".to_string());
    assert_eq!(fixture.hub.write_scope(&request), Scope::Whole);

    request.paths = vec!["src/app.rs".to_string()];
    assert_eq!(
        fixture.hub.write_scope(&request),
        paths(&["src/app.rs"]),
        "the call's own paths come first"
    );

    fixture.hub.note_todos(parent, &[]);
    request.paths.clear();
    request.todo_id = Some("server".to_string());
    assert_eq!(fixture.hub.write_scope(&request), Scope::Whole);
}
