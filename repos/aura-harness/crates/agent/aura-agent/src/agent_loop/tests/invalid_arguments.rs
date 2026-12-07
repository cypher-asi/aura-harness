//! Run the actual sampling loop against repeated validation failures.

use super::*;
use serde_json::json;

fn rejected(error: &str) -> MockExecutor {
    let mut result = ToolCallResult::success("unused", error);
    result.is_error = true;
    result.kind = aura_core_types::ToolResultKind::AgentError;
    MockExecutor {
        results: vec![result],
    }
}

async fn check_stops(tool: &str, error: &str) {
    let mut provider = MockProvider::new();
    for i in 0..8 {
        provider = provider.with_response(MockResponse::tool_use(
            format!("call_{i}"),
            tool,
            json!({"program": "git", "args": [format!("attempt-{i}")], "shell_script": "",
                "to": "RUS685", "prompt": format!("Continue, attempt {i}")}),
        ));
    }
    let agent = AgentLoop::new(AgentLoopConfig::for_agent("claude-test-model"));
    let (tx, mut rx) = mpsc::channel(256);
    let result = agent
        .run_with_events(
            &provider,
            &rejected(error),
            vec![Message::user("continue")],
            vec![ToolDefinition::new(tool, "tool", json!({"type":"object"}))],
            Some(tx),
            None,
        )
        .await
        .unwrap();
    assert_eq!(result.iterations, 4);
    assert!(result.stalled);
    assert!(!result.task_done_completed);
    assert!(result.llm_error.as_deref().unwrap().contains(error));
    assert!(result
        .messages
        .last()
        .unwrap()
        .content
        .iter()
        .any(|b| matches!(b,
        ContentBlock::ToolResult { tool_use_id, is_error: true, .. } if tool_use_id == "call_3")));
    assert!(
        std::iter::from_fn(|| rx.try_recv().ok()).any(|event| matches!(event,
        AgentLoopEvent::Error { code, .. } if code == "tool_no_progress"))
    );
}

#[tokio::test]
async fn repeated_argument_refusals_stop_across_unrelated_tools() {
    for (tool, error) in [
        (
            "run_command",
            "invalid arguments: 'shell_script' is mutually exclusive with 'program' / 'args'",
        ),
        (
            "queue_status",
            "invalid arguments: queue_status: since: premature end of input",
        ),
        (
            "assign",
            "assign: `placement` only sets where a new member runs",
        ),
    ] {
        check_stops(tool, error).await;
    }
}
