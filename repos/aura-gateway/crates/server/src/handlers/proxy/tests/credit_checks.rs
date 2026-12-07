//! Model-aware credit pre-check tests.

use super::*;

#[tokio::test]
async fn credit_check_errors_do_not_echo_the_service_key_or_provider_diagnostics() {
    let app = Router::new().route(
        "/v1/usage/check",
        post(|headers: axum::http::HeaderMap| async move {
            assert_eq!(headers["x-api-key"], "billing-test-key");
            assert!(!headers.contains_key(header::AUTHORIZATION));
            (
                StatusCode::FORBIDDEN,
                "private upstream detail: billing-test-key",
            )
        }),
    );
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let url = format!("http://{}", listener.local_addr().unwrap());
    tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });
    let state = test_state("cookie-secret", url, "unused".into(), None, None);
    let error = billing::check_credits(
        &state.billing_client,
        &state.z_billing_url,
        &state.z_billing_api_key,
        "user",
        1,
        None,
        None,
    )
    .await
    .unwrap_err();
    assert_eq!(
        error.to_string(),
        "Billing service error: z-billing check failed (403 Forbidden)"
    );
}

#[tokio::test]
async fn uses_requested_aura_model_for_model_aware_credit_check() {
    let cookie_secret = "test-cookie-secret";
    let jwt = test_jwt(cookie_secret, "user-credit-check");
    let (billing_url, recorded_requests, _billing_handle) = start_recording_billing(json!({
        "sufficient": false,
        "balance_cents": 1,
        "required_cents": 3,
    }))
    .await;

    let app = router::create_router().with_state(test_state(
        cookie_secret,
        billing_url,
        "unused".to_string(),
        Some("unused".to_string()),
        None,
    ));
    let req = Request::builder()
        .method("POST")
        .uri("/v1/messages")
        .header(header::AUTHORIZATION, format!("Bearer {jwt}"))
        .header(header::CONTENT_TYPE, "application/json")
        .body(Body::from(
            json!({
                "model": "aura-gpt-5-5",
                "max_tokens": 32,
                "messages": [
                    {
                        "role": "user",
                        "content": [{"type": "text", "text": "hello"}]
                    }
                ]
            })
            .to_string(),
        ))
        .unwrap();

    let resp = app.oneshot(req).await.unwrap();
    assert_eq!(resp.status(), StatusCode::PAYMENT_REQUIRED);

    {
        let requests = recorded_requests.lock().unwrap();
        assert_eq!(requests.len(), 1);
        assert_eq!(requests[0]["required_cents"], 0);
        assert_eq!(requests[0]["provider"], "openai");
        assert_eq!(requests[0]["model"], "aura-gpt-5-5");
    }

    let body = axum::body::to_bytes(resp.into_body(), usize::MAX)
        .await
        .expect("response bytes");
    let response: serde_json::Value = serde_json::from_slice(&body).expect("json response");
    assert_eq!(response["error"]["code"], "INSUFFICIENT_CREDITS");
    assert!(response["error"]["message"]
        .as_str()
        .unwrap_or_default()
        .contains("required=3"));
}

#[tokio::test]
async fn uses_fireworks_provider_for_deepseek_v4_credit_check() {
    let cookie_secret = "test-cookie-secret";
    let jwt = test_jwt(cookie_secret, "user-deepseek-credit-check");
    let (billing_url, recorded_requests, _billing_handle) = start_recording_billing(json!({
        "sufficient": false,
        "balance_cents": 1,
        "required_cents": 3,
    }))
    .await;

    let app = router::create_router().with_state(test_state(
        cookie_secret,
        billing_url,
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
                "model": "aura-deepseek-v4-flash",
                "max_tokens": 32,
                "messages": [
                    {
                        "role": "user",
                        "content": [{"type": "text", "text": "hello"}]
                    }
                ]
            })
            .to_string(),
        ))
        .unwrap();

    let resp = app.oneshot(req).await.unwrap();
    assert_eq!(resp.status(), StatusCode::PAYMENT_REQUIRED);

    let requests = recorded_requests.lock().unwrap();
    assert_eq!(requests.len(), 1);
    assert_eq!(requests[0]["provider"], "fireworks");
    assert_eq!(requests[0]["model"], "aura-deepseek-v4-flash");
}

#[tokio::test]
async fn uses_xai_provider_for_grok_credit_check() {
    let cookie_secret = "test-cookie-secret";
    let jwt = test_jwt(cookie_secret, "user-xai-credit-check");
    let (billing_url, recorded_requests, _billing_handle) = start_recording_billing(json!({
        "sufficient": false,
        "balance_cents": 1,
        "required_cents": 3,
    }))
    .await;

    let app = router::create_router().with_state(test_state(
        cookie_secret,
        billing_url,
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
                "model": "aura-grok-4-3",
                "max_tokens": 32,
                "messages": [
                    {
                        "role": "user",
                        "content": [{"type": "text", "text": "hello"}]
                    }
                ]
            })
            .to_string(),
        ))
        .unwrap();

    let resp = app.oneshot(req).await.unwrap();
    assert_eq!(resp.status(), StatusCode::PAYMENT_REQUIRED);

    let requests = recorded_requests.lock().unwrap();
    assert_eq!(requests.len(), 1);
    assert_eq!(requests[0]["provider"], "xai");
    assert_eq!(requests[0]["model"], "aura-grok-4-3");
}

#[tokio::test]
async fn uses_fireworks_provider_for_kimi_k3_credit_check() {
    let cookie_secret = "test-cookie-secret";
    let jwt = test_jwt(cookie_secret, "user-fireworks-kimi-credit-check");
    let (billing_url, recorded_requests, _billing_handle) = start_recording_billing(json!({
        "sufficient": false,
        "balance_cents": 1,
        "required_cents": 3,
    }))
    .await;

    let app = router::create_router().with_state(test_state(
        cookie_secret,
        billing_url,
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
                "model": "aura-kimi-k3",
                "max_tokens": 32,
                "messages": [{
                    "role": "user",
                    "content": [{"type": "text", "text": "hello"}]
                }]
            })
            .to_string(),
        ))
        .unwrap();

    let resp = app.oneshot(req).await.unwrap();
    assert_eq!(resp.status(), StatusCode::PAYMENT_REQUIRED);

    let requests = recorded_requests.lock().unwrap();
    assert_eq!(requests.len(), 1);
    assert_eq!(requests[0]["provider"], "fireworks");
    assert_eq!(requests[0]["model"], "aura-kimi-k3");
}
