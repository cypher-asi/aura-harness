use super::*;
use crate::agent_loop::AgentLoopConfig;
use serde_json::json;

fn call(to: &str) -> ToolCallInfo {
    ToolCallInfo {
        id: "assignment".into(),
        name: "assign".into(),
        input: json!({"to": to, "prompt": "Track landing", "placement": "cloud"}),
    }
}

fn failure(content: &str) -> ToolCallResult {
    ToolCallResult {
        tool_use_id: "assignment".into(),
        content: content.into(),
        is_error: true,
        kind: ToolResultKind::AgentError,
        stop_loop: false,
        file_changes: vec![],
        image: None,
    }
}

fn observe(state: &mut LoopState, call: ToolCallInfo, result: ToolCallResult) -> Option<String> {
    guard(&[call], &[result], state, &mut vec![])
}

#[test]
fn reads_other_recipients_and_other_errors_do_not_hide_a_repeated_failure() {
    let config = AgentLoopConfig::for_agent("test-model");
    let mut state = LoopState::new_for_tests(&config, vec![]);
    let error = failure("placement cannot be used with to");
    for _ in 0..WARN_AFTER {
        assert!(observe(&mut state, call("RUS638"), error.clone()).is_none());
        let read = ToolCallInfo {
            name: "list_agents".into(),
            ..call("RUS638")
        };
        assert!(observe(
            &mut state,
            read,
            ToolCallResult::success("assignment", "members")
        )
        .is_none());
    }
    assert!(observe(&mut state, call("RUS639"), error.clone()).is_none());
    assert!(observe(
        &mut state,
        call("RUS639"),
        ToolCallResult::success("assignment", "assigned")
    )
    .is_none());
    assert!(observe(&mut state, call("RUS638"), failure("different error")).is_none());
    let mut retry = call(" rus638 ");
    retry.input["prompt"] = json!("Please confirm the merge");
    retry.input["placement"] = json!("local");
    retry.input["agent"] = json!("rust-engineer");
    assert!(observe(&mut state, retry, error).is_some());
}

#[test]
fn corrected_assignment_clears_its_recipients_failures() {
    let config = AgentLoopConfig::for_agent("test-model");
    let mut state = LoopState::new_for_tests(&config, vec![]);
    let error = failure("placement cannot be used with to");
    for _ in 0..WARN_AFTER {
        assert!(observe(&mut state, call("RUS638"), error.clone()).is_none());
    }
    let mut corrected = call("RUS638");
    corrected.input.as_object_mut().unwrap().remove("placement");
    assert!(observe(
        &mut state,
        corrected,
        ToolCallResult::success("assignment", "assigned")
    )
    .is_none());
    for _ in 0..WARN_AFTER {
        assert!(observe(&mut state, call("RUS638"), error.clone()).is_none());
    }
    assert!(observe(&mut state, call("RUS638"), error).is_some());
}

#[test]
fn structural_compaction_errors_do_not_spend_the_retry_budget() {
    let config = AgentLoopConfig::for_agent("test-model");
    let mut state = LoopState::new_for_tests(&config, vec![]);
    let mut structural = failure("redacted input");
    structural.kind = ToolResultKind::CompactionStructural;
    for _ in 0..STOP_AFTER + 1 {
        assert!(observe(&mut state, call("RUS638"), structural.clone()).is_none());
    }
    assert!(state.failed_assignment_attempts.is_empty());
}

#[test]
fn new_member_failures_and_missing_recipients_are_also_bounded() {
    for input in [json!({"to": " ", "agent": "rust-engineer"}), json!({})] {
        let config = AgentLoopConfig::for_agent("test-model");
        let mut state = LoopState::new_for_tests(&config, vec![]);
        let mut assignment = call("");
        assignment.input = input;
        for _ in 0..WARN_AFTER {
            assert!(observe(
                &mut state,
                assignment.clone(),
                failure("invalid assignment")
            )
            .is_none());
        }
        assert!(observe(&mut state, assignment, failure("invalid assignment")).is_some());
    }
}
