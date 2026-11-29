
//! Upstream error normalisation tests.

use super::*;

#[tokio::test]
async fn normalizes_upstream_json_errors_to_anthropic_shape() {
    let response = super::normalize_upstream_error(
        StatusCode::BAD_REQUEST,
        br#"{"error":{"message":"tools[0] is invalid"}}"#,
    );

    assert_eq!(response.status(), StatusCode::BAD_REQUEST);

    let bytes = axum::body::to_bytes(response.into_body(), usize::MAX)
        .await
        .expect("response bytes");
    let body: serde_json::Value = serde_json::from_slice(&bytes).expect("json body");

    assert_eq!(body["type"], "error");
    assert_eq!(body["error"]["type"], "invalid_request_error");
    assert_eq!(body["error"]["message"], "tools[0] is invalid");
}

#[tokio::test]
async fn shields_users_from_provider_account_billing_errors() {
    // Anthropic's verbatim message when the *account's* credit balance is
    // depleted. Forwarding this confuses users into thinking it's their
    // own credits, so the user-facing text must be reworded.
    let response = super::normalize_upstream_error(
            StatusCode::BAD_REQUEST,
            br#"{"error":{"message":"Your credit balance is too low to access the Anthropic API. Please go to Plans & Billing to upgrade or purchase credits.","type":"invalid_request_error"}}"#,
        );

    // Anthropic already returns a terminal 400 for account depletion.
    assert_eq!(response.status(), StatusCode::BAD_REQUEST);

    let bytes = axum::body::to_bytes(response.into_body(), usize::MAX)
        .await
        .expect("response bytes");
    let body: serde_json::Value = serde_json::from_slice(&bytes).expect("json body");

    assert_eq!(body["type"], "error");
    assert_eq!(body["error"]["type"], "invalid_request_error");
    assert_eq!(body["error"]["code"], "provider_account_unavailable");
    let message = body["error"]["message"].as_str().expect("message string");
    // Exact rendered text — also guards against stray whitespace from the
    // multi-line string continuations in the source.
    assert_eq!(
        message,
        "AURA is temporarily unable to reach the model provider. This is an issue on our \
             side, not with your account or credits. Please try again shortly."
    );
    // The provider's billing copy must not leak to the end user.
    assert!(!message.to_ascii_lowercase().contains("plans & billing"));
    assert!(!message.to_ascii_lowercase().contains("credit balance"));
}

#[tokio::test]
async fn shields_users_from_fireworks_suspension() {
    // Fireworks' verbatim suspension message leaks the account name and a
    // billing URL, and reads like the *user* is suspended. Must be replaced.
    let response = super::normalize_upstream_error(
            StatusCode::PRECONDITION_FAILED,
            br#"{"error":{"message":"Account acme-7 is suspended, possibly due to reaching the monthly spending limit or failure to pay past invoices. Please go to https://fireworks.ai/account/billing for more information.","type":"api_error"}}"#,
        );

    // Fireworks already returns a terminal 412 for account suspension.
    assert_eq!(response.status(), StatusCode::PRECONDITION_FAILED);

    let bytes = axum::body::to_bytes(response.into_body(), usize::MAX)
        .await
        .expect("response bytes");
    let body: serde_json::Value = serde_json::from_slice(&bytes).expect("json body");
    let message = body["error"]["message"].as_str().expect("message string");

    assert_eq!(body["error"]["code"], "provider_account_unavailable");
    assert_eq!(
        message,
        "AURA is temporarily unable to reach the model provider. This is an issue on our \
             side, not with your account or credits. Please try again shortly."
    );
    // No account id, billing URL, or "suspended" framing reaches the user.
    let lower = message.to_ascii_lowercase();
    assert!(!lower.contains("acme"));
    assert!(!lower.contains("suspended"));
    assert!(!lower.contains("fireworks"));
    assert!(!lower.contains("invoices"));
}

#[tokio::test]
async fn shields_users_from_openai_quota_error() {
    let response = super::normalize_upstream_error(
            StatusCode::TOO_MANY_REQUESTS,
            br#"{"error":{"message":"You exceeded your current quota, please check your plan and billing details.","type":"insufficient_quota"}}"#,
        );

    // Unlike a genuine rate limit, account quota exhaustion cannot recover
    // after a backoff. 424 prevents legacy harnesses retrying it as a 429.
    assert_eq!(response.status(), StatusCode::FAILED_DEPENDENCY);

    let bytes = axum::body::to_bytes(response.into_body(), usize::MAX)
        .await
        .expect("response bytes");
    let body: serde_json::Value = serde_json::from_slice(&bytes).expect("json body");
    let message = body["error"]["message"].as_str().expect("message string");

    assert_eq!(body["error"]["type"], "api_error");
    assert_eq!(body["error"]["code"], "provider_account_unavailable");
    assert_eq!(
        message,
        "AURA is temporarily unable to reach the model provider. This is an issue on our \
             side, not with your account or credits. Please try again shortly."
    );
    assert!(!message.to_ascii_lowercase().contains("quota"));
}

#[tokio::test]
async fn recognizes_structured_account_quota_when_provider_copy_changes() {
    let response = super::normalize_upstream_error(
            StatusCode::TOO_MANY_REQUESTS,
            br#"{"error":{"message":"Capacity unavailable for this request.","type":"insufficient_quota"}}"#,
        );

    assert_eq!(response.status(), StatusCode::FAILED_DEPENDENCY);

    let bytes = axum::body::to_bytes(response.into_body(), usize::MAX)
        .await
        .expect("response bytes");
    let body: serde_json::Value = serde_json::from_slice(&bytes).expect("json body");

    assert_eq!(body["error"]["code"], "provider_account_unavailable");
    assert!(!body["error"]["message"]
        .as_str()
        .expect("message string")
        .contains("Capacity unavailable"));
}

#[tokio::test]
async fn preserves_genuine_provider_rate_limit_as_retryable_429() {
    let response = super::normalize_upstream_error(
            StatusCode::TOO_MANY_REQUESTS,
            br#"{"error":{"message":"Rate limit reached for gpt-5.5 in organization org-xxx. Please try again in 1s.","type":"rate_limit_error"}}"#,
        );

    assert_eq!(response.status(), StatusCode::TOO_MANY_REQUESTS);

    let bytes = axum::body::to_bytes(response.into_body(), usize::MAX)
        .await
        .expect("response bytes");
    let body: serde_json::Value = serde_json::from_slice(&bytes).expect("json body");

    assert_eq!(body["error"]["type"], "rate_limit_error");
    assert!(body["error"].get("code").is_none());
    assert!(body["error"]["message"]
        .as_str()
        .expect("message string")
        .contains("Please try again in 1s"));
}

#[tokio::test]
async fn passes_through_genuine_request_errors() {
    // A real invalid-request error (here an unsupported reasoning effort for a
    // model) is the user's/UI's to act on, so it must NOT be shielded — the
    // provider's actionable message passes through unchanged.
    let response = super::normalize_upstream_error(
            StatusCode::BAD_REQUEST,
            br#"{"error":{"message":"Unsupported value: 'minimal' is not supported with the 'gpt-5.4-nano' model. Supported values are: 'none', 'low', 'medium', 'high', and 'xhigh'.","type":"invalid_request_error"}}"#,
        );

    assert_eq!(response.status(), StatusCode::BAD_REQUEST);

    let bytes = axum::body::to_bytes(response.into_body(), usize::MAX)
        .await
        .expect("response bytes");
    let body: serde_json::Value = serde_json::from_slice(&bytes).expect("json body");
    // Unchanged — the real, actionable provider message reaches the user.
    assert_eq!(
            body["error"]["message"],
            "Unsupported value: 'minimal' is not supported with the 'gpt-5.4-nano' model. Supported values are: 'none', 'low', 'medium', 'high', and 'xhigh'."
        );
}

#[test]
fn detects_provider_account_errors_across_providers() {
    // Anthropic — out of credits.
    assert!(super::is_provider_account_error(
            "Your credit balance is too low to access the Anthropic API. Please go to Plans & Billing to upgrade or purchase credits."
        ));
    // Fireworks — account suspended.
    assert!(super::is_provider_account_error(
            "Account acme-7 is suspended, possibly due to reaching the monthly spending limit or failure to pay past invoices. Please go to https://fireworks.ai/account/billing for more information."
        ));
    // OpenAI — account quota exhausted.
    assert!(super::is_provider_account_error(
        "You exceeded your current quota, please check your plan and billing details."
    ));
    assert!(super::is_provider_account_error("insufficient_quota"));

    // Genuine request errors and transient rate limits carry actionable
    // messages and must NOT be misclassified — they pass through untouched.
    assert!(!super::is_provider_account_error("tools[0] is invalid"));
    assert!(!super::is_provider_account_error(
            "Unsupported value: 'minimal' is not supported with the 'gpt-5.4-nano' model. Supported values are: 'none', 'low', 'medium', 'high', and 'xhigh'."
        ));
    assert!(!super::is_provider_account_error(
        "Rate limit reached for gpt-5.5 in organization org-xxx. Please try again in 1s."
    ));
}

#[tokio::test]
async fn normalizes_unparseable_upstream_errors_without_passthrough() {
    let response = super::normalize_upstream_error(StatusCode::BAD_GATEWAY, b"");

    assert_eq!(response.status(), StatusCode::BAD_GATEWAY);

    let bytes = axum::body::to_bytes(response.into_body(), usize::MAX)
        .await
        .expect("response bytes");
    let body: serde_json::Value = serde_json::from_slice(&bytes).expect("json body");

    assert_eq!(body["type"], "error");
    assert_eq!(body["error"]["type"], "api_error");
    assert_eq!(
        body["error"]["message"],
        "Upstream provider returned HTTP 502"
    );
}
