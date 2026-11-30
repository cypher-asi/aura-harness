//! A Claude plan's 429 read with its extra-usage (Max "overage") headers:
//! while extra usage serves the account the 429 is a throttle to retry,
//! when it refused the call the stop says why, and either way the
//! `unified-*` headers are logged.

use super::support::*;
use crate::anthropic::AnthropicProvider;
use crate::{ExtraUsageRefusal, ModelProvider, ModelRequestKind, ReasonerError};

const RATE_LIMIT_BODY: &str = r#"{"type":"error","error":{"type":"rate_limit_error","message":"This request would exceed your account's rate limit."},"request_id":"req_021"}"#;

const OK_BODY: &str = r#"{"id":"msg_test","type":"message","role":"assistant","content":[{"type":"text","text":"still working"}],"model":"aura-claude-sonnet-4-6","stop_reason":"end_turn","usage":{"input_tokens":10,"output_tokens":5}}"#;

/// A 429 on a refused weekly window that resets in 3d 4h, with
/// `overage` headers (CRLF-separated, may be empty) and `retry-after`.
fn weekly_429(overage: &str, retry_after: u64) -> String {
    let resets_at = crate::limit::now_unix() + 3 * 86_400 + 4 * 3600 + 30;
    let mut headers = format!(
        "Content-Type: application/json\r\n\
         Connection: close\r\n\
         anthropic-ratelimit-unified-status: rejected\r\n\
         anthropic-ratelimit-unified-representative-claim: seven_day\r\n\
         anthropic-ratelimit-unified-7d-utilization: 1.0\r\n\
         anthropic-ratelimit-unified-7d-reset: {resets_at}\r\n\
         retry-after: {retry_after}"
    );
    if !overage.is_empty() {
        headers.push_str("\r\n");
        headers.push_str(overage);
    }
    http_response("429 Too Many Requests", &headers, RATE_LIMIT_BODY)
}

fn ok_response() -> String {
    http_response(
        "200 OK",
        "Content-Type: application/json\r\nConnection: close",
        OK_BODY,
    )
}

/// Send one chat call through a provider allowed `max_retries` retries
/// to a server answering `responses` in turn; hand back the result and
/// how many requests the server saw.
async fn call(
    max_retries: u32,
    responses: Vec<String>,
) -> (Result<crate::ModelResponse, ReasonerError>, usize) {
    let (addr, server) = serve_sequence(responses).await;
    let config = crate::AnthropicConfig {
        max_retries,
        ..proxy_config("aura-claude-sonnet-4-6", addr)
    };
    let request = proxy_request("aura-claude-sonnet-4-6")
        .request_kind(ModelRequestKind::Chat)
        .try_build()
        .unwrap();
    let result = AnthropicProvider::new(config)
        .unwrap()
        .complete(request)
        .await;
    // A bounded wait: a server still waiting for a request the provider
    // never sent fails the test instead of hanging it.
    let requests = tokio::time::timeout(std::time::Duration::from_secs(5), server)
        .await
        .map_or(0, |served| served.unwrap().len());
    (result, requests)
}

#[tokio::test]
async fn on_extra_usage_a_429_is_retried_not_a_stop() {
    for status in ["allowed", "allowed_warning"] {
        let overage = format!("anthropic-ratelimit-unified-overage-status: {status}");
        let (result, requests) = call(1, vec![weekly_429(&overage, 0), ok_response()]).await;
        let response = result.unwrap_or_else(|err| panic!("{status}: retried and served: {err}"));
        assert_eq!(requests, 2, "{status}: the 429 was retried once");
        assert_eq!(response.usage.output_tokens, 5, "{status}");
    }
}

#[tokio::test]
async fn on_extra_usage_a_429_with_no_retries_left_is_a_rate_limit() {
    let overage = "anthropic-ratelimit-unified-overage-status: allowed";
    let (result, _) = call(0, vec![weekly_429(overage, 30)]).await;
    let err = result.unwrap_err();
    assert!(err.limit_reached().is_none(), "not a plan stop: {err}");
    assert!(matches!(err, ReasonerError::RateLimited { .. }), "{err:?}");
}

#[tokio::test]
async fn refused_extra_usage_stops_saying_why() {
    let cases = [
        (
            "out_of_credits",
            ExtraUsageRefusal::OutOfCredits,
            "out of extra-usage credits",
        ),
        (
            "org_level_disabled",
            ExtraUsageRefusal::Off,
            "extra usage is off",
        ),
    ];
    for (reason, refusal, words) in cases {
        let overage = format!(
            "anthropic-ratelimit-unified-overage-status: rejected\r\n\
             anthropic-ratelimit-unified-overage-disabled-reason: {reason}"
        );
        let (result, requests) = call(0, vec![weekly_429(&overage, 277_000)]).await;
        let err = result.unwrap_err();
        let limit = err.limit_reached().expect("a reached limit, not retried");
        assert_eq!(requests, 1, "{reason}: not retried");
        assert_eq!(limit.extra_usage, Some(refusal), "{reason}");
        assert_eq!(limit.window.as_deref(), Some("7d"), "{reason}");
        assert_eq!(
            err.to_string(),
            format!("Claude plan limit reached (weekly window); {words}; it resets in 3d 4h.")
        );
    }
}

/// Synchronous for the same reason as the Cloudflare round-trip test:
/// the global capture subscriber must see the whole call.
#[test]
fn a_limit_stop_logs_the_unified_headers_at_debug_and_warn() {
    let capture = install_console_capture();
    let runtime = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .unwrap();
    let overage = "anthropic-ratelimit-unified-overage-status: rejected\r\n\
                   anthropic-ratelimit-unified-overage-disabled-reason: out_of_credits";
    let (result, _) = runtime.block_on(call(0, vec![weekly_429(overage, 277_000)]));
    let captured = capture.snapshot();
    assert!(result.unwrap_err().limit_reached().is_some());
    let header = "anthropic-ratelimit-unified-overage-disabled-reason=out_of_credits";
    let logged_at = |level: &str| {
        captured
            .lines()
            .any(|line| line.contains(level) && line.contains(header))
    };
    assert!(logged_at("DEBUG"), "debug line with headers:\n{captured}");
    assert!(logged_at("WARN"), "warn line on the stop:\n{captured}");
    assert!(
        captured.contains("anthropic-ratelimit-unified-representative-claim=seven_day"),
        "{captured}"
    );
}
