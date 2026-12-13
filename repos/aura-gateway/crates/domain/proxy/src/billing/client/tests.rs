//! The zpay client against a stub zpay on `127.0.0.1:0`, with a fixed
//! service token: that token sent as the bearer and nothing else, the
//! user named only in the body, and zpay refusing the gateway, down or
//! failing a 503. The zauth sign-in itself is covered in `crate::zauth`.

use std::sync::{Arc, Mutex};

use axum::extract::State;
use axum::http::{HeaderMap, StatusCode};
use axum::routing::post;
use axum::{Json, Router};
use serde_json::{json, Value};

use super::{check_credits, report_image_usage, report_usage, Zpay};
use crate::billing::{ImageUsage, LlmUsage};
use crate::zauth::ServiceToken;
use aura_gateway_core::AppError;

const TOKEN: &str = "eyJhbGciOiJFZERTQSJ9.service.sig";

/// What the stub saw of one request.
#[derive(Debug, Clone)]
struct Seen {
    path: &'static str,
    authorization: Option<String>,
    api_key: Option<String>,
    service_name: Option<String>,
    body: Value,
}

#[derive(Clone)]
struct Stub {
    status: StatusCode,
    seen: Arc<Mutex<Vec<Seen>>>,
}

fn header(headers: &HeaderMap, name: &str) -> Option<String> {
    headers
        .get(name)
        .and_then(|v| v.to_str().ok())
        .map(str::to_string)
}

fn record(stub: &Stub, path: &'static str, headers: &HeaderMap, body: Value) {
    stub.seen.lock().expect("not poisoned").push(Seen {
        path,
        authorization: header(headers, "authorization"),
        api_key: header(headers, "x-api-key"),
        service_name: header(headers, "x-service-name"),
        body,
    });
}

async fn check(
    State(stub): State<Stub>,
    headers: HeaderMap,
    Json(body): Json<Value>,
) -> (StatusCode, Json<Value>) {
    record(&stub, "/v1/usage/check", &headers, body);
    let answer = json!({ "sufficient": true, "balance_cents": 500, "required_cents": 0 });
    (stub.status, Json(answer))
}

async fn usage(
    State(stub): State<Stub>,
    headers: HeaderMap,
    Json(body): Json<Value>,
) -> (StatusCode, Json<Value>) {
    record(&stub, "/v1/usage", &headers, body);
    let answer = json!({
        "success": true, "balance_cents": 490, "cost_cents": 10, "transaction_id": "tx-1",
    });
    (stub.status, Json(answer))
}

/// A stub zpay answering `status`; its origin and what it saw.
async fn serve(status: StatusCode) -> (String, Arc<Mutex<Vec<Seen>>>) {
    let stub = Stub {
        status,
        seen: Arc::default(),
    };
    let seen = stub.seen.clone();
    let app = Router::new()
        .route("/v1/usage/check", post(check))
        .route("/v1/usage", post(usage))
        .with_state(stub);
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0")
        .await
        .expect("binds a loopback port");
    let origin = format!("http://{}", listener.local_addr().expect("has an address"));
    tokio::spawn(async move { axum::serve(listener, app).await });
    (origin, seen)
}

fn zpay(origin: &str) -> Zpay {
    Zpay::new(
        reqwest::Client::new(),
        &format!("{origin}/"),
        ServiceToken::fixed_for_tests(TOKEN),
    )
}

fn image_usage() -> ImageUsage<'static> {
    ImageUsage {
        event_id: "ev-image",
        user_id: "user-1",
        provider: "openai",
        model: "gpt-image-1",
        cost_cents: 4,
    }
}

fn llm_usage() -> LlmUsage<'static> {
    LlmUsage {
        event_id: "ev-llm",
        user_id: "user-1",
        provider: "anthropic",
        model: "claude",
        input_tokens: 10,
        output_tokens: 20,
        cost_cents: Some(3),
        metadata: None,
    }
}

#[tokio::test]
async fn every_call_carries_the_service_token_and_names_the_user_in_the_body() {
    let (origin, seen) = serve(StatusCode::OK).await;
    let zpay = zpay(&origin);

    let balance = check_credits(&zpay, "user-1", 0, Some("anthropic"), Some("claude"))
        .await
        .expect("check answered");
    assert!(balance.sufficient);
    report_image_usage(&zpay, &image_usage())
        .await
        .expect("image debit answered");
    report_usage(&zpay, llm_usage())
        .await
        .expect("llm debit answered");

    let seen = seen.lock().expect("not poisoned").clone();
    let paths: Vec<_> = seen.iter().map(|s| s.path).collect();
    assert_eq!(paths, ["/v1/usage/check", "/v1/usage", "/v1/usage"]);
    for request in &seen {
        assert_eq!(
            request.authorization.as_deref(),
            Some(format!("Bearer {TOKEN}").as_str())
        );
        assert_eq!(request.api_key, None);
        assert_eq!(request.service_name, None);
        assert_eq!(request.body["user_id"], "user-1");
    }
    assert_eq!(seen[1].body["event_id"], "ev-image");
    assert_eq!(seen[2].body["cost_cents"], 3);
}

#[tokio::test]
async fn zpay_refusing_the_gateway_is_billing_unavailable() {
    for status in [StatusCode::UNAUTHORIZED, StatusCode::FORBIDDEN] {
        let (origin, _) = serve(status).await;
        let zpay = zpay(&origin);
        let check = check_credits(&zpay, "user-1", 0, None, None).await;
        assert!(
            matches!(check, Err(AppError::BillingError(_))),
            "{status}: {check:?}"
        );
        let debit = report_usage(&zpay, llm_usage()).await;
        assert!(
            matches!(debit, Err(AppError::BillingError(_))),
            "{status}: {debit:?}"
        );
    }
}

#[tokio::test]
async fn zpay_failing_is_billing_unavailable() {
    let (origin, _) = serve(StatusCode::INTERNAL_SERVER_ERROR).await;
    let zpay = zpay(&origin);
    let check = check_credits(&zpay, "user-1", 0, None, None).await;
    assert!(matches!(check, Err(AppError::BillingError(_))), "{check:?}");
    let debit = report_usage(&zpay, llm_usage()).await;
    assert!(matches!(debit, Err(AppError::BillingError(_))), "{debit:?}");
}

#[tokio::test]
async fn zpay_unreachable_is_billing_unavailable() {
    let zpay = zpay("http://127.0.0.1:9");
    let check = check_credits(&zpay, "user-1", 0, None, None).await;
    assert!(matches!(check, Err(AppError::BillingError(_))), "{check:?}");
    let debit = report_image_usage(&zpay, &image_usage()).await;
    assert!(matches!(debit, Err(AppError::BillingError(_))), "{debit:?}");
}

#[test]
fn the_token_is_never_printed() {
    let shown = format!("{:?}", zpay("http://zpay.example"));
    assert!(!shown.contains("service.sig"), "{shown}");
    assert!(shown.contains("http://zpay.example"), "{shown}");
}
