//! An `assign` call's todo goes to the member its result names.

use super::*;
use crate::types::{ToolCallInfo, ToolCallResult};
use aura_exec_tools::todo::{TodoItem, TodoStatus, ASSIGN_TOOL_NAME};
use serde_json::json;

fn assigned(content: &str, is_error: bool) -> (ToolCallInfo, ToolCallResult) {
    let call = ToolCallInfo {
        id: "as1".to_string(),
        name: ASSIGN_TOOL_NAME.to_string(),
        input: json!({"agent": "rust-engineer", "todo_id": "rows", "subject": "Rows", "prompt": "x"}),
    };
    let result = ToolCallResult {
        tool_use_id: "as1".to_string(),
        content: content.to_string(),
        is_error,
        kind: aura_core_types::ToolResultKind::Ok,
        stop_loop: false,
        file_changes: Vec::new(),
        image: None,
    };
    (call, result)
}

fn state_with_role_assignee() -> LoopState {
    let config = AgentLoopConfig::for_agent("claude-test-model");
    let mut state = LoopState::new_for_tests(&config, vec![]);
    state.result.todos = vec![TodoItem {
        id: "rows".to_string(),
        content: "Queue rows open the agent".to_string(),
        status: TodoStatus::InProgress,
        assignee: Some("rust-engineer".to_string()),
        proof: None,
        needs_user: None,
        after: None,
        paths: Vec::new(),
    }];
    state
}

#[test]
fn an_assigned_todo_takes_the_new_members_code() {
    let mut state = state_with_role_assignee();
    let (call, result) = assigned(
        "Assigned to RUS282 (rust-engineer #282) (new member). Its report will arrive in your inbox.",
        false,
    );
    state.observe_task_results(&[call], &[result], None);
    let todo = &state.result.todos[0];
    assert_eq!(todo.assignee.as_deref(), Some("RUS282"));
    assert_eq!(todo.status, TodoStatus::InProgress, "it is still under way");
}

#[test]
fn a_refused_assignment_leaves_the_todo_as_it_was() {
    let mut state = state_with_role_assignee();
    let (call, result) = assigned("Assigned to RUS282 (x) (y).", true);
    state.observe_task_results(&[call], &[result], None);
    assert_eq!(
        state.result.todos[0].assignee.as_deref(),
        Some("rust-engineer")
    );
}
