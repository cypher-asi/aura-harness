//! Each plan's progress read back from the record
//! ([`recorded_plan_lists`]).

use super::*;
use aura_exec_tools::todo::{TodoItem, TodoStatus};

const AUTH: &str = ".aura/plans/auth_00000001.plan.md";
const DOCS: &str = ".aura/plans/docs_00000002.plan.md";

/// A successful call of `tool` with `args` that answered `result`.
fn call(tool: &str, args: Value, result: &str) -> Transaction {
    decided(tool, args, result, ToolGateVerdict::Approved)
}

/// A call of `tool` with `args`, decided as `decision`, that answered
/// `result`.
fn decided(tool: &str, args: Value, result: &str, decision: ToolGateVerdict) -> Transaction {
    let execution = ToolExecution {
        tool_use_id: "t".into(),
        tool: tool.into(),
        args,
        decision,
        reason: None,
        result: Some(result.to_string()),
        is_error: false,
        duration_ms: None,
        parent_agent_id: AgentId::generate(),
        originating_user_id: String::new(),
    };
    tx(
        TransactionType::ToolExecution,
        serde_json::to_vec(&execution).unwrap(),
    )
}

fn create_plan(path: &str, todos: &[(&str, &str)]) -> Transaction {
    let todos: Vec<Value> = todos
        .iter()
        .map(|(id, content)| json!({"id": id, "content": content}))
        .collect();
    call(
        CREATE_PLAN_TOOL_NAME,
        json!({"name": "n", "todos": todos}),
        &format!("Plan saved: {path}\nCreated plan 'n' with 2 todos:"),
    )
}

fn todo_write(merge: bool, todos: &Value) -> Transaction {
    call(
        TODO_WRITE_TOOL_NAME,
        json!({"merge": merge, "todos": todos}),
        "ok",
    )
}

fn entries(txs: Vec<Transaction>) -> Vec<RecordEntry> {
    txs.into_iter()
        .zip(1..)
        .map(|(tx, seq)| RecordEntry::builder(seq, tx).build())
        .collect()
}

fn statuses(list: &[TodoItem]) -> Vec<(&str, TodoStatus)> {
    list.iter()
        .map(|item| (item.id.as_str(), item.status))
        .collect()
}

#[test]
fn each_plan_keeps_the_list_its_agent_last_left_on_it() {
    let record = entries(vec![
        // A list left over from earlier work is no plan's.
        todo_write(false, &json!([{"id": "old", "content": "Old chore"}])),
        create_plan(AUTH, &[("table", "Add the table"), ("handler", "Write it")]),
        todo_write(
            false,
            &json!([
                {"id": "table", "content": "Add the table", "status": "in_progress"},
                {"id": "handler", "content": "Write it"},
            ]),
        ),
        todo_write(
            true,
            &json!([
                {"id": "table", "status": "completed"},
                {"id": "handler", "status": "completed"},
            ]),
        ),
        create_plan(DOCS, &[("readme", "Update the readme")]),
        todo_write(
            false,
            &json!([{"id": "readme", "content": "Update the readme", "status": "in_progress"}]),
        ),
    ]);
    let lists = recorded_plan_lists(&record);
    assert_eq!(lists.len(), 2, "{lists:?}");
    assert_eq!(
        statuses(&lists[AUTH]),
        [
            ("table", TodoStatus::Completed),
            ("handler", TodoStatus::Completed)
        ],
        "merged into the list it had"
    );
    assert_eq!(statuses(&lists[DOCS]), [("readme", TodoStatus::InProgress)]);
    assert_eq!(latest_plan_path_in(&record).as_deref(), Some(DOCS));
}

#[test]
fn failed_or_refused_calls_change_nothing() {
    let refused = decided(
        TODO_WRITE_TOOL_NAME,
        json!({"todos": [{"id": "table", "content": "Add the table", "status": "completed"}]}),
        "refused",
        ToolGateVerdict::Denied,
    );
    let record = entries(vec![
        create_plan(AUTH, &[("table", "Add the table")]),
        todo_write(false, &json!([{"id": "table", "content": "Add the table"}])),
        refused,
    ]);
    let lists = recorded_plan_lists(&record);
    assert_eq!(statuses(&lists[AUTH]), [("table", TodoStatus::Pending)]);
}

#[test]
fn replay_preserves_parallel_reports_across_partial_replacements() {
    use aura_exec_tools::todo::task_report_line;
    use TodoStatus::{Completed, InProgress, Pending};
    let mut record = entries(vec![
        create_plan(AUTH, &[("a", "A"), ("b", "B"), ("c", "C"), ("d", "D")]),
        todo_write(
            false,
            &json!([
                {"id":"a","content":"A"},{"id":"b","content":"B"},
                {"id":"c","content":"C","status":"in_progress"},{"id":"d","content":"D"}
            ]),
        ),
        call(
            "task",
            json!({"todo_id":"b","spawn_mode":"detached"}),
            "queued",
        ),
        text_tx(
            AgentId::generate(),
            TransactionType::UserPrompt,
            &task_report_line("b", true, None),
        ),
        call("task", json!({"todo_id":"d"}), "done"),
        todo_write(
            false,
            &json!([{"id":"c","content":"C","status":"in_progress"}]),
        ),
    ]);
    let lists = recorded_plan_lists(&record);
    assert_eq!(
        statuses(&lists[AUTH]),
        [
            ("a", Pending),
            ("b", Completed),
            ("c", InProgress),
            ("d", Completed)
        ]
    );
    record.truncate(3);
    let lists = recorded_plan_lists(&record);
    assert_eq!(
        statuses(&lists[AUTH]),
        [
            ("a", Pending),
            ("b", InProgress),
            ("c", InProgress),
            ("d", Pending)
        ]
    );
}
