//! `GET /v1/auth/me` through the gateway's router: a valid token answers
//! its user ID alone, uncached; no token or a garbage one is refused.

use axum::body::Body;
use axum::http::{header, Request, StatusCode};
use axum::Router;
use serde_json::{json, Value};
use tower::ServiceExt;

use crate::handlers::proxy::tests::{test_jwt, test_state};
use crate::router;

const SECRET: &str = "auth-me-test-secret";

fn gateway() -> Router {
    // Nothing upstream is called, so the billing URL is never used.
    router::create_router().with_state(test_state(
        SECRET,
        "http://127.0.0.1:9".to_string(),
        "unused".to_string(),
        None,
        None,
    ))
}

/// The status, `cache-control` header and JSON body for `GET
/// /v1/auth/me` with `authorization`, if any.
async fn me_with(authorization: Option<&str>) -> (StatusCode, Option<String>, Value) {
    let mut request = Request::builder().method("GET").uri("/v1/auth/me");
    if let Some(authorization) = authorization {
        request = request.header(header::AUTHORIZATION, authorization);
    }
    let response = gateway()
        .oneshot(request.body(Body::empty()).unwrap())
        .await
        .unwrap();
    let status = response.status();
    let cache_control = response
        .headers()
        .get(header::CACHE_CONTROL)
        .map(|v| v.to_str().unwrap().to_string());
    let bytes = axum::body::to_bytes(response.into_body(), 1 << 20)
        .await
        .unwrap();
    let body = serde_json::from_slice(&bytes).unwrap_or(Value::Null);
    (status, cache_control, body)
}

#[tokio::test]
async fn a_valid_token_answers_its_user_id_alone_and_uncached() {
    let jwt = test_jwt(SECRET, "user-auth-me");
    let (status, cache_control, body) = me_with(Some(&format!("Bearer {jwt}"))).await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(cache_control.as_deref(), Some("no-store"));
    assert_eq!(body, json!({"user_id": "user-auth-me"}));
}

#[tokio::test]
async fn a_request_without_a_token_is_unauthorized() {
    let (status, _, body) = me_with(None).await;
    assert_eq!(status, StatusCode::UNAUTHORIZED);
    assert_eq!(body["error"]["code"], "UNAUTHORIZED");
}

#[tokio::test]
async fn a_garbage_token_is_unauthorized() {
    let (status, _, body) = me_with(Some("Bearer not-a-jwt")).await;
    assert_eq!(status, StatusCode::UNAUTHORIZED);
    assert_eq!(body["error"]["code"], "UNAUTHORIZED");
}

#[tokio::test]
async fn a_token_signed_with_another_secret_is_unauthorized() {
    let jwt = test_jwt("some-other-secret", "user-auth-me");
    let (status, _, body) = me_with(Some(&format!("Bearer {jwt}"))).await;
    assert_eq!(status, StatusCode::UNAUTHORIZED);
    assert_eq!(body["error"]["code"], "UNAUTHORIZED");
}
