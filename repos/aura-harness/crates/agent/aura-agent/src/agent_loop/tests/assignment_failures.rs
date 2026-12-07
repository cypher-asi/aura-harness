use super::*;
use serde_json::json;

const PLACEMENT_ERROR: &str = "assign: `placement` only sets where a new member runs; \
    leave `placement` out to give work to the member in `to`.";

fn failing_executor() -> MockExecutor {
    MockExecutor {
        results: vec![ToolCallResult {
            tool_use_id: "unused".into(),
            content: PLACEMENT_ERROR.into(),
            is_error: true,
            kind: aura_core_types::ToolResultKind::AgentError,
            stop_loop: false,
            file_changes: vec![],
            image: None,
        }],
    }
}

fn repeated_assignments(attempts: usize) -> MockProvider {
    let mut provider = MockProvider::new();
    for i in 0..attempts {
        provider = provider.with_response(MockResponse::tool_use(
            format!("assign_{i}"),
            "assign",
            json!({"to": "RUS638", "agent": "rust-engineer", "placement": "cloud",
                "subject": "Confirm landing", "prompt": format!("Track landing, attempt {i}")}),
        ));
    }
    provider
}

#[tokio::test]
async fn repeated_assignment_failure_warns_then_stops_with_actionable_feedback() {
    let provider = repeated_assignments(8);
    let agent = AgentLoop::new(AgentLoopConfig::for_agent("claude-test-model"));
    let tools = vec![ToolDefinition::new(
        "assign",
        "Assign",
        json!({"type":"object"}),
    )];
    let (tx, mut rx) = mpsc::channel(256);
    let result = agent
        .run_with_events(
            &provider,
            &failing_executor(),
            vec![Message::user("Confirm landing")],
            tools,
            Some(tx),
            None,
        )
        .await
        .unwrap();

    assert_eq!(
        result.iterations, 4,
        "changed wording must not buy endless retries"
    );
    assert!(result.stalled);
    assert!(!result.llm_unavailable && !result.task_done_completed);
    let error = result.llm_error.as_deref().unwrap();
    assert!(
        error.contains("RUS638") && error.contains(PLACEMENT_ERROR),
        "{error}"
    );
    assert!(result
        .messages
        .iter()
        .any(|m| m.text_content().contains("Do not repeat")));
    assert!(
        result
            .messages
            .last()
            .unwrap()
            .content
            .iter()
            .any(|b| matches!(b,
        ContentBlock::ToolResult { tool_use_id, is_error: true, .. } if tool_use_id == "assign_3"))
    );
    assert!(
        std::iter::from_fn(|| rx.try_recv().ok()).any(|e| matches!(e,
        AgentLoopEvent::Error { code, message, recoverable: false }
            if code == "tool_no_progress" && message.contains(PLACEMENT_ERROR)))
    );
}
