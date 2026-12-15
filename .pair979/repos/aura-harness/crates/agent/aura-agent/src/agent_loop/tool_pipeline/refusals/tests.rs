use super::*;
use crate::AgentLoopConfig;

fn state() -> LoopState {
    LoopState::new_for_tests(&AgentLoopConfig::for_agent("claude-test-model"), vec![])
}

fn attempt(
    state: &mut LoopState,
    warnings: &mut Vec<String>,
    tool: &str,
    input: serde_json::Value,
    error: Option<&str>,
) -> Option<String> {
    let call = ToolCallInfo {
        id: "call".into(),
        name: tool.into(),
        input,
    };
    let mut result = ToolCallResult::success("call", error.unwrap_or("ok"));
    result.is_error = error.is_some();
    result.kind = if result.is_error {
        ToolResultKind::AgentError
    } else {
        ToolResultKind::Ok
    };
    guard(&[call], &[result], state, warnings)
}

#[test]
fn validation_errors_count_across_different_commands_and_status_reads() {
    let mut state = state();
    let mut warnings = vec![];
    let error =
        Some("invalid arguments: 'shell_script' is mutually exclusive with 'program' / 'args'");
    for program in ["git", "cargo", "rg"] {
        assert!(attempt(
            &mut state,
            &mut warnings,
            "run_command",
            json!({"program": program}),
            error
        )
        .is_none());
        assert!(attempt(&mut state, &mut warnings, "read_file", json!({}), None).is_none());
    }
    assert_eq!(warnings.len(), 1);
    assert!(attempt(
        &mut state,
        &mut warnings,
        "run_command",
        json!({"program": "ls"}),
        error
    )
    .is_some());
    assert_eq!(state.decisions.len(), 2);
}

#[test]
fn successful_calls_reset_only_their_tool_and_assignment_target() {
    let mut state = state();
    let mut warnings = vec![];
    for _ in 0..3 {
        for to in ["RUS685", "RUS686"] {
            assert!(attempt(
                &mut state,
                &mut warnings,
                "assign",
                json!({"to": to}),
                Some("assign: refused")
            )
            .is_none());
        }
    }
    assert!(attempt(
        &mut state,
        &mut warnings,
        "assign",
        json!({"to": " @rus685 "}),
        None
    )
    .is_none());
    assert!(attempt(
        &mut state,
        &mut warnings,
        "assign",
        json!({"to": "RUS685"}),
        Some("assign: refused")
    )
    .is_none());
    assert!(attempt(
        &mut state,
        &mut warnings,
        "assign",
        json!({"to": "RUS686"}),
        Some("assign: refused")
    )
    .is_some());
}

#[test]
fn ordinary_command_failures_and_compaction_markers_do_not_trip_the_guard() {
    let mut state = state();
    let mut warnings = vec![];
    for _ in 0..5 {
        assert!(attempt(
            &mut state,
            &mut warnings,
            "run_command",
            json!({}),
            Some("exit code 1")
        )
        .is_none());
        let call = ToolCallInfo {
            id: "call".into(),
            name: "assign".into(),
            input: json!({}),
        };
        let mut result = ToolCallResult::success("call", "redacted input");
        result.is_error = true;
        result.kind = ToolResultKind::CompactionStructural;
        assert!(guard(&[call], &[result], &mut state, &mut warnings).is_none());
    }
    assert!(state.failed_tool_attempts.is_empty());
}

#[test]
fn a_success_or_a_new_validation_error_gets_a_fresh_budget() {
    let mut state = state();
    let mut warnings = vec![];
    for _ in 0..3 {
        assert!(attempt(
            &mut state,
            &mut warnings,
            "queue_status",
            json!({}),
            Some("invalid arguments: since")
        )
        .is_none());
    }
    assert!(attempt(
        &mut state,
        &mut warnings,
        "queue_status",
        json!({}),
        Some("invalid arguments: limit")
    )
    .is_none());
    assert!(attempt(&mut state, &mut warnings, "queue_status", json!({}), None).is_none());
    assert!(attempt(
        &mut state,
        &mut warnings,
        "queue_status",
        json!({}),
        Some("invalid arguments: since")
    )
    .is_none());
    assert_eq!(state.failed_tool_attempts.len(), 1);
}

#[test]
fn a_failed_assignment_gets_contract_guidance_once_per_refusal() {
    let mut state = state();
    let mut warnings = vec![];
    for _ in 0..2 {
        assert!(attempt(
            &mut state,
            &mut warnings,
            "assign",
            json!({"to": "RUS685"}),
            Some("unknown agent")
        )
        .is_none());
    }
    assert_eq!(warnings.len(), 1);
    assert!(warnings[0].contains("existing member, set `to`"));
    assert!(attempt(
        &mut state,
        &mut warnings,
        "run_command",
        json!({}),
        Some("exit code 1")
    )
    .is_none());
    assert_eq!(warnings.len(), 1);
}
