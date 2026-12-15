use crate::agent_loop::iteration::{looks_like_rate_limited, LlmCallError};

#[test]
fn from_reasoner_error_maps_rate_limited_variant() {
    let err = aura_model::ReasonerError::RateLimited {
        message: "429 too many requests (retry after 7 seconds)".to_string(),
        retry_after: Some(std::time::Duration::from_secs(7)),
    };
    match LlmCallError::from_reasoner_error(&err) {
        LlmCallError::RateLimited(msg) => {
            assert!(msg.contains("retry after 7 seconds"), "message: {msg}");
        }
        _ => panic!("expected RateLimited"),
    }
}

#[test]
fn from_reasoner_error_marks_refused_credentials() {
    let err = aura_model::ReasonerError::Api {
        status: 401,
        message: "claude plan models are not available in this session".to_string(),
    };
    assert!(matches!(
        LlmCallError::from_reasoner_error(&err),
        LlmCallError::Unauthorized(_)
    ));
}

#[test]
fn from_reasoner_error_classifies_transient_5xx_as_unavailable() {
    // After the provider exhausts its own retry/fallback chain a
    // `Transient` reaches the agent loop. The loop has nowhere left to
    // retry to, so it surfaces as `Unavailable` (`llm_error: ...`, like
    // `Fatal`) rather than `RateLimited` — the latter would falsely
    // signal "client should wait and retry" to SSE consumers.
    let err = aura_model::ReasonerError::Transient {
        status: 502,
        message: "bad gateway".to_string(),
        retry_after: None,
    };
    assert!(matches!(
        LlmCallError::from_reasoner_error(&err),
        LlmCallError::Unavailable(_)
    ));
}

#[test]
fn from_reasoner_error_recovers_rate_limited_across_kernel_boundary() {
    // Matches what `KernelModelGateway::complete_streaming` produces
    // when the kernel stringifies a rate-limit error:
    //     ReasonerError::Internal("kernel reason_streaming error: reasoner error: Rate limited: ...")
    let err = aura_model::ReasonerError::Internal(
        "kernel reason_streaming error: reasoner error: Rate limited: \
         Anthropic API error: 429 Too Many Requests - \
         {\"error\":{\"code\":\"RATE_LIMITED\",\"message\":\"Too many requests. Retry after 7 seconds.\"}}"
            .to_string(),
    );
    assert!(
        matches!(
            LlmCallError::from_reasoner_error(&err),
            LlmCallError::RateLimited(_)
        ),
        "expected prose-based rate-limit recovery to kick in"
    );
}

#[test]
fn from_reasoner_error_does_not_confuse_other_errors_with_rate_limited() {
    let err = aura_model::ReasonerError::Api {
        status: 500,
        message: "internal server error".to_string(),
    };
    assert!(matches!(
        LlmCallError::from_reasoner_error(&err),
        LlmCallError::Unavailable(_)
    ));
    let err = aura_model::ReasonerError::Api {
        status: 400,
        message: "invalid tool schema".to_string(),
    };
    assert!(matches!(
        LlmCallError::from_reasoner_error(&err),
        LlmCallError::Fatal(_)
    ));
}

/// A spent plan limit, as the Anthropic provider reports one.
fn weekly_limit() -> aura_model::ReasonerError {
    aura_model::ReasonerError::LimitReached(Box::new(aura_model::LimitReached {
        plan: Some(aura_model::Plan::Claude),
        status: 429,
        window: Some("7d".to_string()),
        resets_at: Some(1_764_554_400),
        wait: Some(std::time::Duration::from_secs(3 * 86_400 + 4 * 3_600)),
        message: "429 Too Many Requests".to_string(),
        request_id: Some("req_011".to_string()),
        extra_usage: None,
        account: None,
    }))
}

#[test]
fn a_reached_limit_ends_the_turn_with_its_summary_and_no_retry() {
    let err = LlmCallError::from_reasoner_error(&weekly_limit());
    assert!(matches!(err, LlmCallError::LimitReached(_)));
    let mut result = crate::types::AgentLoopResult::default();
    let (tx, mut rx) = tokio::sync::mpsc::channel(4);
    err.apply(&mut result, Some(&tx));

    let summary = "Claude plan limit reached (weekly window); it resets in 3d 4h.";
    assert!(result.limit_reached && result.llm_unavailable);
    assert!(!result.insufficient_credits);
    assert_eq!(result.llm_error.as_deref(), Some(summary));
    match rx.try_recv() {
        Ok(crate::events::AgentLoopEvent::Error {
            code,
            message,
            recoverable,
        }) => {
            assert_eq!(code, crate::events::ERROR_LIMIT_REACHED);
            assert_eq!(message, summary);
            assert!(!recoverable);
        }
        other => panic!("expected the limit's error event, got {other:?}"),
    }
}

#[test]
fn a_rate_limit_still_says_clients_may_retry() {
    let err = aura_model::ReasonerError::RateLimited {
        message: "Rate limited: slow down".to_string(),
        retry_after: None,
    };
    let mut result = crate::types::AgentLoopResult::default();
    let (tx, mut rx) = tokio::sync::mpsc::channel(4);
    LlmCallError::from_reasoner_error(&err).apply(&mut result, Some(&tx));
    assert!(!result.limit_reached);
    assert!(matches!(
        rx.try_recv(),
        Ok(crate::events::AgentLoopEvent::Error { code, recoverable: true, .. }) if code == "rate_limit"
    ));
}

#[test]
fn looks_like_rate_limited_is_case_insensitive() {
    assert!(looks_like_rate_limited("Rate Limited: boom"));
    assert!(looks_like_rate_limited("Too Many Requests"));
    assert!(looks_like_rate_limited("code: RATE_LIMITED"));
    assert!(!looks_like_rate_limited("invalid api key"));
}
