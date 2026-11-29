//! Normalisation of upstream provider errors into Anthropic-shaped responses.

use super::*;

pub(super) fn normalize_upstream_error(status: StatusCode, error_body: &[u8]) -> Response {
    let raw_message = extract_upstream_error_message(error_body)
        .unwrap_or_else(|| format!("Upstream provider returned HTTP {}", status.as_u16()));
    let provider_account_error =
        is_provider_account_error(&raw_message) || has_provider_account_error_code(error_body);

    // When the upstream provider ACCOUNT has a billing/account problem — out of
    // credits, suspended, or over its spend quota (a single shared key, never
    // the end user's) — the provider's raw copy (e.g. Anthropic "credit balance
    // too low — Plans & Billing", Fireworks "Account X is suspended", OpenAI
    // "exceeded your current quota") both makes users think it's *their* fault
    // and can leak our account identifiers. Log it loudly so we notice and fix
    // the account, and replace only the user-facing text with a clear our-side
    // message.
    let message = if provider_account_error {
        tracing::error!(
            upstream_status = %status,
            upstream_message = %raw_message,
            "Upstream provider account has a billing/account problem (out of credits, suspended, \
             or over quota) — fix the shared provider account; users are shielded with a generic \
             message"
        );
        "AURA is temporarily unable to reach the model provider. This is an issue on our side, \
         not with your account or credits. Please try again shortly."
            .to_string()
    } else {
        raw_message
    };

    // OpenAI reports an exhausted account quota as 429, even though waiting
    // cannot recover it. Legacy harnesses retry every 429, so normalize this
    // one account-level case to 424 Failed Dependency. Genuine provider rate
    // limits keep their original 429 and Retry-After semantics.
    let response_status = if provider_account_error && status == StatusCode::TOO_MANY_REQUESTS {
        StatusCode::FAILED_DEPENDENCY
    } else {
        status
    };
    let mut error = serde_json::json!({
        "type": anthropic_error_type(response_status),
        "message": message,
    });
    if provider_account_error {
        error["code"] = serde_json::Value::String("provider_account_unavailable".to_string());
    }

    (
        response_status,
        [(header::CONTENT_TYPE, "application/json".to_string())],
        Body::from(
            serde_json::json!({
                "type": "error",
                "error": error,
            })
            .to_string(),
        ),
    )
        .into_response()
}

/// Detect an upstream error that means *the shared provider account* has an
/// account-level problem — out of credits, suspended, or over its spend quota —
/// as opposed to a genuine malformed request. End users never supply their own
/// provider key, so any of these is by definition our account: safe to detect
/// and replace the user-facing text.
///
/// Matches deliberately-specific phrases per provider, NOT bare
/// "billing"/"quota"/"limit", so genuine request errors and transient rate
/// limits (which carry their own actionable messages and should pass through)
/// are never misclassified.
pub(super) fn is_provider_account_error(message: &str) -> bool {
    let m = message.to_ascii_lowercase();
    // Anthropic — out of credits.
    m.contains("credit balance is too low")
        || m.contains("plans & billing")
        || m.contains("plans and billing")
        // Fireworks — account suspended / unpaid / budget cap.
        || m.contains("is suspended")
        || m.contains("spending limit")
        || m.contains("past invoices")
        || m.contains("failure to pay")
        // OpenAI — account quota exhausted (NOT transient rate-limit).
        || m.contains("insufficient_quota")
        || m.contains("exceeded your current quota")
}

fn has_provider_account_error_code(error_body: &[u8]) -> bool {
    serde_json::from_slice::<serde_json::Value>(error_body)
        .ok()
        .is_some_and(|value| {
            ["/error/type", "/error/code"].iter().any(|pointer| {
                value
                    .pointer(pointer)
                    .and_then(serde_json::Value::as_str)
                    .is_some_and(|code| code.eq_ignore_ascii_case("insufficient_quota"))
            })
        })
}

fn anthropic_error_type(status: StatusCode) -> &'static str {
    match status {
        StatusCode::BAD_REQUEST => "invalid_request_error",
        StatusCode::UNAUTHORIZED => "authentication_error",
        StatusCode::FORBIDDEN => "permission_error",
        StatusCode::NOT_FOUND => "not_found_error",
        StatusCode::PAYLOAD_TOO_LARGE => "request_too_large",
        StatusCode::TOO_MANY_REQUESTS => "rate_limit_error",
        status if status.as_u16() == 529 => "overloaded_error",
        _ => "api_error",
    }
}

fn extract_upstream_error_message(error_body: &[u8]) -> Option<String> {
    serde_json::from_slice::<serde_json::Value>(error_body)
        .ok()
        .and_then(|value| {
            value
                .pointer("/error/message")
                .and_then(serde_json::Value::as_str)
                .or_else(|| {
                    value
                        .pointer("/message")
                        .and_then(serde_json::Value::as_str)
                })
                .or_else(|| value.pointer("/error").and_then(serde_json::Value::as_str))
                .map(str::trim)
                .filter(|message| !message.is_empty())
                .map(str::to_string)
        })
        .or_else(|| {
            std::str::from_utf8(error_body)
                .ok()
                .map(str::trim)
                .filter(|message| !message.is_empty())
                .map(str::to_string)
        })
}
