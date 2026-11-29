//! A todo list rebuilt from a conversation keeps the proof its reports
//! gave: a `task` call's result proves its todo done only when it says
//! nothing was pushed.

use super::*;
use aura_core_types::TodoProof;
use aura_exec_tools::todo::{task_report_line, TodoStatus};

/// A conversation that lists todo 1 and hands it to a `task` call whose
/// result says `result`.
fn handed(result: &str) -> Vec<Message> {
    let list = serde_json::json!({"todos": [{"id": "1", "content": "fix it"}]});
    let call = serde_json::json!({"subagent_type": "coder", "prompt": "Fix it", "todo_id": "1"});
    vec![
        Message {
            role: Role::Assistant,
            content: vec![
                ContentBlock::ToolUse {
                    id: "w".into(),
                    name: TODO_WRITE_TOOL_NAME.into(),
                    input: list,
                },
                ContentBlock::ToolUse {
                    id: "t".into(),
                    name: TASK_TOOL_NAME.into(),
                    input: call,
                },
            ],
        },
        Message {
            role: Role::User,
            content: vec![ContentBlock::ToolResult {
                tool_use_id: "t".into(),
                content: ToolResultContent::Text(result.into()),
                is_error: false,
            }],
        },
    ]
}

#[test]
fn a_subagent_that_changed_no_file_proves_its_todo_done() {
    let result = format!("Done.\n\n{}", task_report_line("1", true, Some(&[])));
    let [todo] = todos_from_history(&handed(&result)).try_into().unwrap();
    assert_eq!(todo.status, TodoStatus::Completed);
    assert!(todo.proof.as_ref().is_some_and(TodoProof::is_verified));
}

#[test]
fn a_subagent_that_changed_files_without_shipping_leaves_its_todo_closed() {
    for result in [
        format!("Edited 2 files.\n\n{}", task_report_line("1", true, None)),
        "Done, no report line.".to_string(),
    ] {
        let [todo] = todos_from_history(&handed(&result)).try_into().unwrap();
        assert_eq!(todo.status, TodoStatus::Completed, "{result}");
        assert_eq!(todo.proof, Some(TodoProof::Reported { pushed: None }));
        assert!(!todo.proof.as_ref().is_some_and(TodoProof::is_verified));
    }
}
