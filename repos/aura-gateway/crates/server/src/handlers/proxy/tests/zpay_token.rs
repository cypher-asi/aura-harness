//! zpay is called with the caller's own token: the credit check of a
//! model call carries the request's bearer and no gateway key, and zpay
//! refusing that token is a 403, not a 401 or a 503.

use axum::http::HeaderMap;

use super::*;

/// What a stub zpay saw of a credit check: `Authorization` and `x-api-key`.
type SeenHeaders = Arc<Mutex<Vec<(Option<String>, Option<String>)>>>;

/// A stub zpay whose credit check answers `status` (with enough credits
/// when it is 200), recording the headers of each check.
async fn start_header_recording_zpay(status: StatusCode) -> (String, SeenHeaders) {
    let seen: SeenHeaders = Arc::default();
    let seen_by_route = Arc::clone(&seen);
    let app = Router::new().route(
        "/v1/usage/check",
        post(move |headers: HeaderMap| {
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
                    .push((header("authorization"), header("x-api-key")));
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
async fn model_call(cookie_secret: &str, zpay_url: String, jwt: &str) -> StatusCode {
    let app = router::create_router().with_state(test_state(
        cookie_secret,
        zpay_url,
        "unused".to_string(),
        None,
        None,
    ));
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
async fn the_credit_check_carries_the_callers_token_and_no_gateway_key() {
    let cookie_secret = "test-cookie-secret";
    let jwt = test_jwt(cookie_secret, "user-own-token");
    let (zpay_url, seen) = start_header_recording_zpay(StatusCode::OK).await;

    let status = model_call(cookie_secret, zpay_url, &jwt).await;
    assert_eq!(status, StatusCode::PAYMENT_REQUIRED);

    let seen = seen.lock().unwrap();
    assert_eq!(seen.len(), 1);
    let (authorization, api_key) = &seen[0];
    assert_eq!(
        authorization.as_deref(),
        Some(format!("Bearer {jwt}").as_str())
    );
    assert_eq!(api_key, &None);
}

#[tokio::test]
async fn zpay_refusing_the_callers_token_is_forbidden() {
    let cookie_secret = "test-cookie-secret";
    let jwt = test_jwt(cookie_secret, "user-zpay-refuses");
    for zpay_status in [StatusCode::UNAUTHORIZED, StatusCode::FORBIDDEN] {
        let (zpay_url, _) = start_header_recording_zpay(zpay_status).await;
        let status = model_call(cookie_secret, zpay_url, &jwt).await;
        assert_eq!(status, StatusCode::FORBIDDEN, "zpay answered {zpay_status}");
    }
}
