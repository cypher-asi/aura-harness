//! zpay is called with the gateway's own zauth service token: the credit
//! check of a model call carries that token, never the caller's, and
//! names the caller in its body; zpay refusing the gateway is billing
//! unavailable (503), not the caller's fault.

use axum::http::HeaderMap;
use serde_json::Value;

use super::*;

/// What a stub zpay saw of a credit check: `Authorization`, `x-api-key`
/// and the body.
type SeenHeaders = Arc<Mutex<Vec<(Option<String>, Option<String>, Value)>>>;

/// A stub zpay whose credit check answers `status` (with enough credits
/// when it is 200), recording the headers of each check.
async fn start_header_recording_zpay(status: StatusCode) -> (String, SeenHeaders) {
    let seen: SeenHeaders = Arc::default();
    let seen_by_route = Arc::clone(&seen);
    let app = Router::new().route(
        "/v1/usage/check",
        post(move |headers: HeaderMap, Json(body): Json<Value>| {
            let seen = Arc::clone(&seen_by_route);
            async move {
                let header = |name: &str| {
                    headers
                        .get(name)
                        .and_then(|v| v.to_str().ok())
                        .map(str::to_string)
                };
                seen.lock()
                    .unwrap()
                    .push((header("authorization"), header("x-api-key"), body));
                let answer = json!({
                    "sufficient": false, "balance_cents": 0, "required_cents": 1,
                });
                (status, Json(answer))
            }
        }),
    );
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let url = format!("http://{}", listener.local_addr().unwrap());
    tokio::spawn(async move {
        axum::serve(listener, app).await.ok();
    });
    (url, seen)
}

/// A model call signed in with `jwt`, against a gateway billing at `zpay_url`.
async fn model_call(zpay_url: String, jwt: &str) -> StatusCode {
    let app =
        router::create_router().with_state(test_state(zpay_url, "unused".to_string(), None, None));
    let req = Request::builder()
        .method("POST")
        .uri("/v1/messages")
        .header(header::AUTHORIZATION, format!("Bearer {jwt}"))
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
    app.oneshot(req).await.unwrap().status()
}

#[tokio::test]
async fn the_credit_check_carries_the_service_token_not_the_callers() {
    let jwt = test_jwt("user-own-token");
    let (zpay_url, seen) = start_header_recording_zpay(StatusCode::OK).await;

    let status = model_call(zpay_url, &jwt).await;
    assert_eq!(status, StatusCode::PAYMENT_REQUIRED);

    let seen = seen.lock().unwrap();
    assert_eq!(seen.len(), 1);
    let (authorization, api_key, body) = &seen[0];
    assert_eq!(
        authorization.as_deref(),
        Some(format!("Bearer {TEST_SERVICE_TOKEN}").as_str())
    );
    assert_eq!(api_key, &None);
    assert_eq!(body["user_id"], "user-own-token");
}

#[tokio::test]
async fn zpay_refusing_the_gateway_is_billing_unavailable() {
    let jwt = test_jwt("user-zpay-refuses");
    for zpay_status in [StatusCode::UNAUTHORIZED, StatusCode::FORBIDDEN] {
        let (zpay_url, _) = start_header_recording_zpay(zpay_status).await;
        let status = model_call(zpay_url, &jwt).await;
        assert_eq!(
            status,
            StatusCode::SERVICE_UNAVAILABLE,
            "zpay answered {zpay_status}"
        );
    }
}
