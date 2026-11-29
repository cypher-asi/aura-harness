//! What the record of a failed model call shows: its error, the class of
//! failure for the group column, and the facts of the ERROR section.
//! Records from before `error_detail` are read from their error text.

use super::*;
use aura_model::{window_label, ErrorKind, ErrorReport};

/// The error of a failed model call; `None` when the call succeeded. A
/// stream that broke says `status: failed`; a call that got no answer at
/// all (an error or timeout before any stream) says `stop_reason: Error`,
/// which no answer has. The summary of its `error_detail` when it has
/// one, else the error as it was raised.
pub(crate) fn reasoning_error(payload: &Value) -> Option<&str> {
    let text = |key: &str| payload.get(key).and_then(Value::as_str);
    let summary = payload
        .pointer("/error_detail/summary")
        .and_then(Value::as_str);
    (text("status") == Some("failed") || text("stop_reason") == Some("Error"))
        .then(|| summary.or_else(|| text("error")).unwrap_or(""))
}

/// Short class of a failed model call whose error is `error`, at most 7
/// characters: from the kind its `error_detail` names, else read from
/// the error.
pub(super) fn error_class(payload: &Value, error: &str) -> &'static str {
    recorded_kind(payload).map_or_else(|| llm_error_class(error), kind_class)
}

fn recorded_kind(payload: &Value) -> Option<ErrorKind> {
    let kind = payload.pointer("/error_detail/kind")?;
    serde_json::from_value(kind.clone()).ok()
}

/// Short class of a failure of `kind`, at most 7 characters.
pub(super) const fn kind_class(kind: ErrorKind) -> &'static str {
    match kind {
        ErrorKind::LimitReached => "limit",
        ErrorKind::RateLimited => "rate",
        ErrorKind::Overloaded => "busy",
        ErrorKind::InsufficientCredits => "credits",
        ErrorKind::Unauthorized | ErrorKind::Forbidden => "auth",
        ErrorKind::NotFound => "missing",
        ErrorKind::BadRequest => "request",
        ErrorKind::PromptTooLong => "context",
        ErrorKind::ProviderUnavailable => "quota",
        ErrorKind::ServerError => "server",
        ErrorKind::CloudflareBlock => "waf",
        ErrorKind::Network => "network",
        ErrorKind::Timeout => "timeout",
        ErrorKind::StreamInterrupted => "stream",
        ErrorKind::Parse => "parse",
        ErrorKind::ContractViolation => "invalid",
        ErrorKind::Internal => "other",
    }
}

/// Short class of a model call error, at most 7 characters.
pub(super) fn llm_error_class(error: &str) -> &'static str {
    let error = error.to_ascii_lowercase();
    let mentions = |needles: &[&str]| needles.iter().any(|needle| error.contains(needle));
    if mentions(&["429", "rate limit", "rate_limit"]) {
        "rate"
    } else if mentions(&["529", "overloaded"]) {
        "busy"
    } else if mentions(&["timeout", "timed out"]) {
        "timeout"
    } else if mentions(&[
        "401",
        "403",
        "unauthorized",
        "forbidden",
        "api key",
        "authentication",
    ]) {
        "auth"
    } else if mentions(&["stream"]) {
        "stream"
    } else {
        "other"
    }
}

/// The facts of a failed model call on one line, for its record's ERROR
/// section: the kind of failure, the provider's status, error type, code
/// and request id, the limit window and when it resets, the attempts and
/// how long they took. `None` for a call that did not fail, or whose
/// record predates `error_detail`.
pub(super) fn failed_call_facts(payload: &Value) -> Option<String> {
    reasoning_error(payload)?;
    let detail = payload.get("error_detail")?;
    let report: ErrorReport = serde_json::from_value(detail.clone()).ok()?;
    let kind = detail.get("kind").and_then(Value::as_str).unwrap_or("");
    let attempts = payload.get("attempts").and_then(Value::as_u64);
    let facts: Vec<String> = [
        Some(kind.to_string()),
        report.status.map(|status| format!("HTTP {status}")),
        report.provider_type,
        report.provider_code,
        report.request_id.map(|id| format!("request {id}")),
        report
            .window
            .map(|window| format!("{} window", window_label(&window))),
        resets(report.resets_at, report.retry_after_s),
        attempts.map(|n| format!("{n} attempt{}", if n == 1 { "" } else { "s" })),
        payload
            .get("duration_ms")
            .and_then(Value::as_u64)
            .map(format_duration_ms),
    ]
    .into_iter()
    .flatten()
    .filter(|fact| !fact.is_empty())
    .collect();
    Some(facts.join(" · "))
}

/// When a limit resets, at `resets_at` (Unix seconds) in local time, or
/// in `retry_after_s` seconds when only that is known.
fn resets(resets_at: Option<u64>, retry_after_s: Option<u64>) -> Option<String> {
    let at = resets_at
        .and_then(|secs| i64::try_from(secs).ok())
        .and_then(|secs| chrono::DateTime::from_timestamp(secs, 0));
    match (at, retry_after_s) {
        (Some(at), _) => Some(format!(
            "resets {}",
            at.with_timezone(&chrono::Local).format("%a %b %-d, %H:%M")
        )),
        (None, Some(secs)) => Some(format!(
            "retry after {}",
            aura_core_types::time::format_duration(secs)
        )),
        (None, None) => None,
    }
}
