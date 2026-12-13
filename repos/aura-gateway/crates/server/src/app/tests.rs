//! The router built from settings: it starts with none at all, still
//! takes zauth tokens, and a provider without a key is a clear error.

use axum::body::Body;
use axum::http::{header, Request, StatusCode};
use axum::Router;
use serde_json::{json, Value};
use tower::ServiceExt;

use super::*;
use crate::test_zauth;

/// Settings pointing zauth (and aura-api) at a fresh zauth stub, zpay at
/// a closed port, and nothing else: no provider key, no secret.
fn signed_in_settings() -> Settings {
    let origin = test_zauth::start_stub();
    Settings::from_pairs([
        (ZAUTH_URL_ENV, origin.as_str()),
        (ZAUTH_ISSUER_ENV, test_zauth::ISSUER),
        (ZAUTH_AUDIENCE_ENV, test_zauth::AUDIENCE),
        (AURA_API_ORIGIN_ENV, origin.as_str()),
        ("ZPAY_URL", "http://127.0.0.1:9"),
    ])
}

/// The status and JSON body `router` answers `request` with.
async fn call(router: Router, request: Request<Body>) -> (StatusCode, Value) {
    let response = router.oneshot(request).await.unwrap();
    let status = response.status();
    let bytes = axum::body::to_bytes(response.into_body(), 1 << 20)
        .await
        .unwrap();
    (
        status,
        serde_json::from_slice(&bytes).unwrap_or(Value::Null),
    )
}

fn get(path: &str, token: Option<&str>) -> Request<Body> {
    let mut request = Request::get(path);
    if let Some(token) = token {
        request = request.header(header::AUTHORIZATION, format!("Bearer {token}"));
    }
    request.body(Body::empty()).unwrap()
}

#[test]
fn the_built_in_watermark_is_a_png() {
    assert!(DEFAULT_WATERMARK.starts_with(b"\x89PNG"));
}

#[tokio::test]
async fn the_gateway_starts_with_no_settings_and_is_healthy() {
    let router = router_from(&Settings::default())
        .await
        .expect("no setting is required");
    let (status, body) = call(router, get("/health", None)).await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(body["status"], "ok");
}

#[tokio::test]
async fn a_zauth_token_signs_in_with_no_secret_set() {
    let router = router_from(&signed_in_settings()).await.unwrap();
    let token = test_zauth::token("zid-user-1");
    let (status, body) = call(router, get("/v1/auth/me", Some(&token))).await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(body, json!({ "user_id": "zid-user-1" }));
}

#[tokio::test]
async fn a_token_signed_by_another_key_is_refused() {
    let router = router_from(&signed_in_settings()).await.unwrap();
    let token = test_zauth::forged_token("zid-user-1");
    let (status, body) = call(router, get("/v1/auth/me", Some(&token))).await;
    assert_eq!(status, StatusCode::UNAUTHORIZED);
    assert_eq!(body["error"]["code"], "UNAUTHORIZED");
}

#[tokio::test]
async fn a_model_without_a_provider_key_is_a_clear_error_before_billing() {
    // zpay is a closed port: reaching it would be a different error.
    let router = router_from(&signed_in_settings()).await.unwrap();
    let token = test_zauth::token("zid-user-1");
    let request = Request::post("/v1/messages")
        .header(header::AUTHORIZATION, format!("Bearer {token}"))
        .header(header::CONTENT_TYPE, "application/json")
        .body(Body::from(
            json!({
                "model": "claude-sonnet-5",
                "max_tokens": 16,
                "messages": [{ "role": "user", "content": "hello" }],
            })
            .to_string(),
        ))
        .unwrap();
    let (status, body) = call(router, request).await;
    assert_eq!(status, StatusCode::BAD_REQUEST);
    let message = body["error"]["message"].as_str().unwrap_or_default();
    assert!(
        message.contains("Anthropic provider not configured"),
        "{body}"
    );
}

#[tokio::test]
async fn a_malformed_setting_is_named_in_the_error() {
    let settings = Settings::from_pairs([(TRUSTED_PROXY_HOPS_ENV, "many")]);
    let error = router_from(&settings).await.unwrap_err();
    assert!(
        error.to_string().contains(TRUSTED_PROXY_HOPS_ENV),
        "{error}"
    );
}

#[tokio::test]
async fn a_partial_zauth_sign_in_for_zpay_stops_startup() {
    let settings =
        Settings::from_pairs([("ZAUTH_IDENTITY_ID", "c6f4fde9-84f5-43c0-8080-d3ea50806d9c")]);
    let error = router_from(&settings).await.unwrap_err();
    let message = error.to_string();
    assert!(message.contains("ZAUTH_MACHINE_ID"), "{message}");
    assert!(message.contains("ZAUTH_MACHINE_KEY"), "{message}");
}
