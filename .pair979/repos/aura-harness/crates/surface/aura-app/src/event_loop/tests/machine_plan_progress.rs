//! A cloud member's plans show how far it got: their steps follow the
//! todo lists in its record. The bug: every plan on a member's machine
//! read 0/N in the channel's TASKS tab, finished and landed or not, as
//! nothing on the machine moves a plan file's steps and the hub followed
//! only the plan the factory was building, and only until a restart.

use super::*;
use crate::event_loop::cloud::machine_views;
use crate::event_loop::factory::Flows;
use crate::record_loader::recorded_plans_of;
use aura_core_types::{RecordEntry, ToolExecution, ToolGateVerdict, Transaction, TransactionType};
use aura_exec_tools::plan_tools::{
    PlanFile, PlanMeta, PlanTodo, TodoStatus, CREATE_PLAN_TOOL_NAME,
};
use aura_exec_tools::todo::TODO_WRITE_TOOL_NAME;
use aura_store_db::{ReadStore, WriteStore};

const FLAKY: &str = ".aura/plans/fix-flaky-test_00000001.plan.md";
const OTHERS: &str = ".aura/plans/someone-elses_00000002.plan.md";
const STEPS: [(&str, &str); 3] = [
    ("find", "Find why it flakes"),
    ("fix", "Fix the test"),
    ("ship", "Ship it"),
];

/// Append to `agent`'s record a successful call of `tool` with `args`
/// that answered `result`.
fn record_call(
    fixture: &Fixture,
    agent: AgentId,
    tool: &str,
    args: serde_json::Value,
    result: &str,
) {
    let execution = ToolExecution {
        tool_use_id: format!("{tool}-call"),
        tool: tool.to_string(),
        args,
        decision: ToolGateVerdict::Approved,
        reason: None,
        result: Some(result.to_string()),
        is_error: false,
        duration_ms: None,
        parent_agent_id: agent,
        originating_user_id: String::new(),
    };
    let payload = serde_json::to_vec(&execution).unwrap();
    let tx = Transaction::new_chained(agent, TransactionType::ToolExecution, payload, None);
    let seq = fixture.store.get_head_seq(agent).unwrap() + 1;
    let entry = RecordEntry::builder(seq, tx).build();
    fixture
        .store
        .append_entry_direct(agent, seq, &entry)
        .unwrap();
}

/// A plan file at rest on a machine: every step pending.
fn pending_text(name: &str, steps: &[(&str, &str)]) -> String {
    PlanFile {
        meta: PlanMeta {
            name: name.to_string(),
            todos: steps
                .iter()
                .map(|(id, content)| PlanTodo {
                    id: (*id).to_string(),
                    content: (*content).to_string(),
                    status: TodoStatus::Pending,
                    assignee: None,
                    phase: None,
                })
                .collect(),
            ..PlanMeta::default()
        },
        body: "Steps.".to_string(),
    }
    .render()
}

#[tokio::test]
async fn a_cloud_members_finished_plan_reads_done_from_its_record() {
    let (fixture, _commands) = fixture();
    let member = fixture.second;
    let todos: Vec<serde_json::Value> = STEPS
        .iter()
        .map(|(id, content)| serde_json::json!({"id": id, "content": content}))
        .collect();
    let saved = format!("Plan saved: {FLAKY}\nCreated plan 'Fix' with 3 todos:");
    let plan_args = serde_json::json!({"name": "Fix", "todos": todos.clone()});
    record_call(&fixture, member, CREATE_PLAN_TOOL_NAME, plan_args, &saved);
    record_call(
        &fixture,
        member,
        TODO_WRITE_TOOL_NAME,
        serde_json::json!({"merge": false, "todos": todos}),
        "ok",
    );
    for (id, _) in STEPS {
        let done = serde_json::json!({"merge": true, "todos": [{"id": id, "status": "completed"}]});
        record_call(&fixture, member, TODO_WRITE_TOOL_NAME, done, "ok");
    }

    // As an app started since reads it: the factory follows no plan.
    let recorded = recorded_plans_of(fixture.store.as_ref(), member);
    let plans = vec![
        (FLAKY.to_string(), pending_text("Fix", &STEPS)),
        (
            OTHERS.to_string(),
            pending_text("Theirs", &[("a", "One"), ("b", "Two")]),
        ),
    ];
    let folder = tempfile::tempdir().unwrap();
    let (views, strip) = machine_views(&Flows::default(), member, folder.path(), plans, &recorded);

    let progress: Vec<(&str, (usize, usize))> = views
        .iter()
        .map(|view| (view.path.as_str(), view.progress()))
        .collect();
    assert_eq!(
        progress,
        [(FLAKY, (3, 3)), (OTHERS, (0, 2))],
        "its own plan reads done; a plan it never worked on stays as it is"
    );
    assert!(strip.is_none(), "a finished plan leaves the strip");
}
