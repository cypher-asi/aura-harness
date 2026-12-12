use crate::{router, state::AppState};
use aura_gateway_auth::{InternalToken, TokenValidator};
use aura_gateway_proxy::billing;
use axum::body::Body;
use axum::http::{header, Request, StatusCode};
use axum::routing::post;
use axum::{Json, Router};
use jsonwebtoken::{encode, Algorithm, EncodingKey, Header};
use serde::Serialize;
use serde_json::json;
use std::sync::{Arc, Mutex};
use tokio::net::TcpListener;
use tower::ServiceExt;

mod credit_checks;
mod live_smoke;
mod live_smoke_xai_fireworks;
mod provider_controls;
mod public_guest_ip;
mod upstream_errors;
mod usage_billing;
mod zpay_token;

// Submodules call these as `super::name`, as they did before the split.
use super::{
    apply_provider_request_controls, is_provider_account_error, normalize_upstream_error,
    resolve_provider_api_key, spawn_post_request_tasks,
};

const SELF_SIGNED_KID: &str = "jFNXMnFjGrSoDafnLQBohoCNalWcFcTjnKEbkRzWFBHyYJFikdLMHP";

#[derive(Debug, Serialize)]
struct TestClaims {
    id: String,
}

#[test]
fn public_guest_is_excluded_from_persisted_usage() {
    assert!(super::is_public_guest(
        aura_gateway_auth::PUBLIC_GUEST_USER_ID
    ));
    assert!(!super::is_public_guest("auth0|customer-725"));
}

#[test]
fn anthropic_requests_receive_trusted_opaque_user_metadata() {
    let mut body = json!({
        "model": "claude-sonnet-5",
        "metadata": { "user_id": "client-supplied" }
    });

    super::set_anthropic_user_metadata(&mut body, "aura-user-123").unwrap();

    assert_eq!(body["metadata"]["user_id"], "aura-user-123");
}

async fn start_mock_billing() -> (String, tokio::task::JoinHandle<()>) {
    let app = Router::new()
        .route(
            "/v1/usage/check",
            post(|| async {
                Json(json!({
                    "sufficient": true,
                    "balance_cents": 1_000_000,
                    "required_cents": 1,
                }))
            }),
        )
        .route(
            "/v1/usage",
            post(|| async {
                Json(json!({
                    "success": true,
                    "balance_cents": 999_999,
                    "cost_cents": 1,
                    "transaction_id": "txn_test",
                }))
            }),
        );

    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    let url = format!("http://{addr}");
    let handle = tokio::spawn(async move {
        axum::serve(listener, app).await.ok();
    });
    (url, handle)
}

async fn start_recording_billing(
    check_response: serde_json::Value,
) -> (
    String,
    Arc<Mutex<Vec<serde_json::Value>>>,
    tokio::task::JoinHandle<()>,
) {
    let recorded_requests = Arc::new(Mutex::new(Vec::new()));
    let recorded_for_check = Arc::clone(&recorded_requests);
    let recorded_for_usage = Arc::clone(&recorded_requests);
    let check_response_for_route = check_response.clone();

    let app = Router::new()
        .route(
            "/v1/usage/check",
            post(move |axum::Json(body): axum::Json<serde_json::Value>| {
                let recorded_for_check = Arc::clone(&recorded_for_check);
                let check_response = check_response_for_route.clone();
                async move {
                    recorded_for_check.lock().unwrap().push(body);
                    Json(check_response)
                }
            }),
        )
        .route(
            "/v1/usage",
            post(move |axum::Json(body): axum::Json<serde_json::Value>| {
                let recorded_for_usage = Arc::clone(&recorded_for_usage);
                async move {
                    let cost_cents = body
                        .get("cost_cents")
                        .and_then(serde_json::Value::as_i64)
                        .unwrap_or(1);
                    recorded_for_usage.lock().unwrap().push(body);
                    Json(json!({
                        "success": true,
                        "balance_cents": 999_999,
                        "cost_cents": cost_cents,
                        "transaction_id": "txn_test",
                    }))
                }
            }),
        );

    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    let url = format!("http://{addr}");
    let handle = tokio::spawn(async move {
        axum::serve(listener, app).await.ok();
    });
    (url, recorded_requests, handle)
}

pub(crate) fn test_jwt(secret: &str, user_id: &str) -> String {
    let mut header = Header::new(Algorithm::HS256);
    header.kid = Some(SELF_SIGNED_KID.to_string());
    encode(
        &header,
        &TestClaims {
            id: user_id.to_string(),
        },
        &EncodingKey::from_secret(secret.as_bytes()),
    )
    .expect("test jwt")
}

/// A signed-in user `user_id`, with a token of its own for zpay.
pub(crate) fn test_auth(user_id: &str) -> aura_gateway_auth::AuthUser {
    aura_gateway_auth::AuthUser {
        user_id: user_id.to_string(),
        claims: serde_json::from_value(json!({ "id": user_id })).expect("claims"),
        token: aura_gateway_auth::UserToken::new(format!("token-of-{user_id}")),
    }
}

pub(crate) fn test_state(
    cookie_secret: &str,
    billing_url: String,
    anthropic_api_key: String,
    openai_api_key: Option<String>,
    fireworks_api_key: Option<String>,
) -> AppState {
    AppState {
        validator: TokenValidator::new(
            "example.auth0.test".to_string(),
            "aura-gateway-tests".to_string(),
            cookie_secret.to_string(),
        ),
        internal_token: InternalToken("internal-test-token".to_string()),
        public_rate_limiter: std::sync::Arc::new(aura_gateway_auth::PublicRateLimiter::new()),
        trusted_proxies: aura_gateway_auth::TrustedProxies::default(),
        http_client: reqwest::Client::new(),
        rate_limiter: std::sync::Arc::new(aura_gateway_proxy::rate_limit::RateLimiter::new(
            120, 60,
        )),
        anthropic_api_key,
        openai_api_key,
        xai_api_key: None,
        moonshot_api_key: None,
        fireworks_api_key,
        deepseek_api_key: None,
        google_api_key: None,
        tripo_api_key: None,
        ark_api_key: None,
        zpay_url: billing_url,
        aura_network_url: None,
        aura_network_token: None,
        aura_storage_url: None,
        aura_storage_token: None,
        s3_config: None,
        watermark_bytes: None,
    }
}
