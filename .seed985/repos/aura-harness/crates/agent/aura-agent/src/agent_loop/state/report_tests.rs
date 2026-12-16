//! A report that comes with a turn's prompt closes its todo as the turn
//! starts. The bug: it was only read after the turn's first model call,
//! so the todo stayed open in the drawer, the task board and the plan for
//! as long as that call took, and for good when it failed or was stopped.

use super::*;
use crate::agent_loop::AgentLoop;
use crate::events::{AgentLoopEvent, PROGRESS_TODOS_UPDATED};
use crate::types::{AgentToolExecutor, ToolCallInfo, ToolCallResult};
use aura_exec_tools::todo::{task_report_line, TodoItem, TodoStatus};
use aura_model::MockProvider;
use tokio::sync::mpsc;
use tokio_util::sync::CancellationToken;

/// A config whose todo list holds `t1`, handed out and under way.
fn config_with_handed_todo() -> AgentLoopConfig {
    AgentLoopConfig {
        initial_todos: vec![TodoItem {
            id: "t1".to_string(),
            content: "Fix the footer".to_string(),
            status: TodoStatus::InProgress,
            assignee: Some("RUS1".to_string()),
            proof: None,
            needs_user: None,
            after: None,
            paths: Vec::new(),
        }],
        ..AgentLoopConfig::for_agent("claude-test-model")
    }
}

/// The conversation of a lead whose member just reported `t1` done.
fn reported_back() -> Vec<Message> {
    let report = format!(
        "RUS1 replied: Footer\n\nDone.\n{}",
        task_report_line("t1", true, Some(&[]))
    );
    vec![
        Message::user("Fix the footer"),
        Message::assistant("Assigned it."),
        Message::user(report),
    ]
}

/// The todo lists `rx` carried, in order.
fn todo_updates(rx: &mut mpsc::Receiver<AgentLoopEvent>) -> Vec<Vec<TodoItem>> {
    let mut lists = Vec::new();
    while let Ok(event) = rx.try_recv() {
        if let AgentLoopEvent::Progress {
            stage,
            message: Some(json),
            ..
        } = event
        {
            if stage == PROGRESS_TODOS_UPDATED {
                lists.push(serde_json::from_str(&json).unwrap());
            }
        }
    }
    lists
}

#[test]
fn a_report_in_the_prompt_closes_its_todo_once() {
    let config = config_with_handed_todo();
    let mut state = LoopState::new_for_tests(&config, reported_back());
    let (tx, mut rx) = mpsc::channel(8);

    state.observe_arrived_reports(Some(&tx));
    assert_eq!(state.result.todos[0].status, TodoStatus::Completed);
    let lists = todo_updates(&mut rx);
    assert_eq!(lists.len(), 1, "the client hears of it at once");
    assert_eq!(lists[0][0].status, TodoStatus::Completed);

    state.observe_arrived_reports(Some(&tx));
    assert!(todo_updates(&mut rx).is_empty(), "a report counts once");
}

struct NoTools;

#[async_trait::async_trait]
impl AgentToolExecutor for NoTools {
    async fn execute(&self, _calls: &[ToolCallInfo]) -> Vec<ToolCallResult> {
        Vec::new()
    }
}

#[tokio::test]
async fn a_report_closes_its_todo_even_when_no_model_call_runs() {
    let agent = AgentLoop::new(config_with_handed_todo());
    let provider = MockProvider::simple_response("Noted.");
    let (tx, mut rx) = mpsc::channel(64);
    let stopped = CancellationToken::new();
    stopped.cancel();

    let result = agent
        .run_with_events(
            &provider,
            &NoTools,
            reported_back(),
            Vec::new(),
            Some(tx),
            Some(stopped),
        )
        .await
        .unwrap();

    assert_eq!(result.iterations, 0, "no model call ran");
    assert_eq!(result.todos[0].status, TodoStatus::Completed);
    let lists = todo_updates(&mut rx);
    assert!(
        lists
            .iter()
            .any(|list| list[0].status == TodoStatus::Completed),
        "the drawer, task board and plan hear of it: {lists:?}"
    );
}
