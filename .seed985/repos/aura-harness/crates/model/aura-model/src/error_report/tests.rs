use super::*;

fn api(status: u16, message: &str) -> ReasonerError {
    ReasonerError::Api {
        status,
        message: message.to_string(),
    }
}

#[test]
fn a_rate_limit_reports_the_providers_type_words_and_request() {
    let err = ReasonerError::RateLimited {
        message: "Model provider API error: 429 Too Many Requests - \
                  {\"type\":\"error\",\"error\":{\"type\":\"rate_limit_error\",\
                  \"message\":\"Slow down.\"},\"request_id\":\"req_1\"} (retry after 7 seconds)"
            .to_string(),
        retry_after: Some(Duration::from_secs(7)),
    };
    let report = err.report();
    assert_eq!(report.kind, ErrorKind::RateLimited);
    assert_eq!(report.status, Some(429));
    assert_eq!(report.provider_type.as_deref(), Some("rate_limit_error"));
    assert_eq!(report.provider_message.as_deref(), Some("Slow down."));
    assert_eq!(report.request_id.as_deref(), Some("req_1"));
    assert_eq!(report.retry_after_s, Some(7));
    assert!(report.retryable);
    assert_eq!(report.summary, "Rate limited (429): Slow down.");
}

#[test]
fn overload_is_told_from_a_rate_limit() {
    let err = ReasonerError::RateLimited {
        message: "Model provider API error: 529 <unknown status code> - \
                  {\"type\":\"error\",\"error\":{\"type\":\"overloaded_error\",\"message\":\"Overloaded\"}}"
            .to_string(),
        retry_after: None,
    };
    let report = err.report();
    assert_eq!(report.kind, ErrorKind::Overloaded);
    assert_eq!(report.status, Some(529));
    assert_eq!(report.summary, "The model is overloaded (529): Overloaded");
}

#[test]
fn refusals_are_kinded_by_status() {
    let account = api(
        424,
        "424 Failed Dependency - {\"error\":{\"code\":\"provider_account_unavailable\",\
         \"type\":\"api_error\",\"message\":\"The upstream account is out of quota.\"}}",
    );
    let report = account.report();
    assert_eq!(report.kind, ErrorKind::ProviderUnavailable);
    assert_eq!(
        report.provider_code.as_deref(),
        Some("provider_account_unavailable")
    );
    assert!(!report.retryable);

    for (status, kind) in [
        (400, ErrorKind::BadRequest),
        (401, ErrorKind::Unauthorized),
        (403, ErrorKind::Forbidden),
        (404, ErrorKind::NotFound),
        (413, ErrorKind::PromptTooLong),
        (500, ErrorKind::ServerError),
    ] {
        let report = api(status, &format!("{status} - {{}}")).report();
        assert_eq!(report.kind, kind, "{status}");
        assert_eq!(report.status, Some(status));
    }
    let too_long = api(400, "400 Bad Request - prompt is too long: 210000 tokens");
    assert_eq!(too_long.report().kind, ErrorKind::PromptTooLong);
}

#[test]
fn chatgpt_words_are_kept_whole() {
    let report = api(401, "ChatGPT: token expired - sign in again").report();
    assert_eq!(report.kind, ErrorKind::Unauthorized);
    assert_eq!(
        report.provider_message.as_deref(),
        Some("ChatGPT: token expired - sign in again")
    );
}

#[test]
fn failures_without_an_answer_are_kinded_too() {
    let timeout = ReasonerError::Timeout.report();
    assert_eq!(timeout.kind, ErrorKind::Timeout);
    assert_eq!(timeout.summary, "The model did not answer in time.");
    let network = ReasonerError::Request("connection reset".to_string()).report();
    assert_eq!(network.kind, ErrorKind::Network);
    assert_eq!(
        network.summary,
        "Could not reach the model: connection reset"
    );
    let cloudflare = ReasonerError::Transient {
        status: 403,
        message: "LLM proxy returned Cloudflare block (403; request_id=cf-1)".to_string(),
        retry_after: None,
    };
    assert_eq!(cloudflare.report().kind, ErrorKind::CloudflareBlock);
    assert!(cloudflare.report().retryable);
}

#[test]
fn stream_errors_read_their_type() {
    let report = ErrorReport::stream("overloaded_error: Overloaded", Some("req_9"));
    assert_eq!(report.kind, ErrorKind::Overloaded);
    assert_eq!(report.provider_type.as_deref(), Some("overloaded_error"));
    assert_eq!(report.request_id.as_deref(), Some("req_9"));
    assert_eq!(report.summary, "The model is overloaded: Overloaded");
    let cut = ErrorReport::stream("connection reset by peer", None);
    assert_eq!(cut.kind, ErrorKind::StreamInterrupted);
    assert!(cut.provider_type.is_none());
}

#[test]
fn a_timeout_names_the_retry_it_was_waiting_on() {
    let retry = RetryInfo {
        reason: "overloaded_529".to_string(),
        attempt: 4,
        wait_ms: 8_000,
        provider: "anthropic".to_string(),
        model: "claude-opus-4-7".to_string(),
        status: Some(529),
        message: Some("Overloaded".to_string()),
        plan_fallback: None,
        plan_switch: None,
    };
    let report = ErrorReport::timed_out(Duration::from_secs(120), Some(&retry));
    assert_eq!(report.kind, ErrorKind::Timeout);
    assert_eq!(
        report.summary,
        "The model did not answer within 2m; it was retrying after a 529 overload (attempt 4)."
    );
    assert_eq!(
        retry.progress_message(),
        "Retrying in 8s after a 529 overload (attempt 4)"
    );
    let plain = ErrorReport::timed_out(Duration::from_secs(120), None);
    assert_eq!(plain.summary, "The model did not answer within 2m.");
}

#[test]
fn a_report_round_trips_and_leaves_out_what_it_lacks() {
    let report = ReasonerError::Timeout.report();
    let json = serde_json::to_value(&report).unwrap();
    assert_eq!(json["kind"], "timeout");
    assert!(json.get("status").is_none());
    let back: ErrorReport = serde_json::from_value(json).unwrap();
    assert_eq!(back, report);
}
