
//! Live smoke tests against Anthropic, OpenAI, and Google.

use super::*;

#[tokio::test]
async fn anthropic_live_smoke_for_aura_managed_model() {
    dotenvy::dotenv().ok();
    let Some(anthropic_api_key) = std::env::var("ANTHROPIC_API_KEY")
        .ok()
        .filter(|value| !value.trim().is_empty())
    else {
        eprintln!("skipping Anthropic live smoke test because ANTHROPIC_API_KEY is missing");
        return;
    };

    let cookie_secret = "test-cookie-secret";
    let jwt = test_jwt(cookie_secret, "user-anthropic-smoke");
    let (billing_url, _billing_handle) = start_mock_billing().await;

    let app = router::create_router().with_state(test_state(
        cookie_secret,
        billing_url,
        anthropic_api_key,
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
                "model": "aura-claude-sonnet-4-6",
                "max_tokens": 32,
                "temperature": 0,
                "messages": [
                    {
                        "role": "user",
                        "content": [
                            {
                                "type": "text",
                                "text": "Reply with exactly ANTHROPIC_OK and nothing else."
                            }
                        ]
                    }
                ]
            })
            .to_string(),
        ))
        .unwrap();

    let resp = app.oneshot(req).await.unwrap();
    assert_eq!(resp.status(), StatusCode::OK);

    let bytes = axum::body::to_bytes(resp.into_body(), usize::MAX)
        .await
        .expect("response bytes");
    let response: serde_json::Value =
        serde_json::from_slice(&bytes).expect("normalized anthropic response");
    assert_eq!(response["model"], "aura-claude-sonnet-4-6");
    let text = response["content"]
        .as_array()
        .and_then(|blocks| {
            blocks.iter().find_map(|block| {
                (block.get("type").and_then(|v| v.as_str()) == Some("text"))
                    .then(|| block.get("text").and_then(|v| v.as_str()))
                    .flatten()
            })
        })
        .unwrap_or_default();
    assert!(
        text.contains("ANTHROPIC_OK"),
        "expected live Anthropic response to contain ANTHROPIC_OK, got: {text}"
    );
    assert!(
        response["usage"]["input_tokens"]
            .as_u64()
            .unwrap_or_default()
            > 0,
        "expected Anthropic input token count to be populated: {response}"
    );
    assert!(
        response["usage"]["output_tokens"]
            .as_u64()
            .unwrap_or_default()
            > 0,
        "expected Anthropic output token count to be populated: {response}"
    );
}

#[tokio::test]
async fn openai_live_smoke_for_aura_managed_model() {
    dotenvy::dotenv().ok();
    let Some(openai_api_key) = std::env::var("OPENAI_API_KEY")
        .ok()
        .filter(|value| !value.trim().is_empty())
    else {
        eprintln!("skipping OpenAI live smoke test because OPENAI_API_KEY is missing");
        return;
    };

    let cookie_secret = "test-cookie-secret";
    let jwt = test_jwt(cookie_secret, "user-openai-smoke");
    let (billing_url, _billing_handle) = start_mock_billing().await;

    let app = router::create_router().with_state(test_state(
        cookie_secret,
        billing_url,
        "unused".to_string(),
        Some(openai_api_key),
        None,
    ));
    let req = Request::builder()
        .method("POST")
        .uri("/v1/messages")
        .header(header::AUTHORIZATION, format!("Bearer {jwt}"))
        .header(header::CONTENT_TYPE, "application/json")
        .body(Body::from(
            json!({
                "model": "aura-gpt-5-4-mini",
                "max_tokens": 32,
                "temperature": 0,
                "messages": [
                    {
                        "role": "user",
                        "content": [
                            {
                                "type": "text",
                                "text": "Reply with exactly OPENAI_OK and nothing else."
                            }
                        ]
                    }
                ]
            })
            .to_string(),
        ))
        .unwrap();

    let resp = app.oneshot(req).await.unwrap();
    assert_eq!(resp.status(), StatusCode::OK);

    let bytes = axum::body::to_bytes(resp.into_body(), usize::MAX)
        .await
        .expect("response bytes");
    let response: serde_json::Value =
        serde_json::from_slice(&bytes).expect("normalized anthropic response");
    assert_eq!(response["model"], "aura-gpt-5-4-mini");
    let text = response["content"]
        .as_array()
        .and_then(|blocks| {
            blocks.iter().find_map(|block| {
                (block.get("type").and_then(|v| v.as_str()) == Some("text"))
                    .then(|| block.get("text").and_then(|v| v.as_str()))
                    .flatten()
            })
        })
        .unwrap_or_default();
    assert!(
        text.contains("OPENAI_OK"),
        "expected live OpenAI response to contain OPENAI_OK, got: {text}"
    );
    assert!(
        response["usage"]["input_tokens"]
            .as_u64()
            .unwrap_or_default()
            > 0,
        "expected OpenAI input token count to be populated: {response}"
    );
    assert!(
        response["usage"]["output_tokens"]
            .as_u64()
            .unwrap_or_default()
            > 0,
        "expected OpenAI output token count to be populated: {response}"
    );
}

#[tokio::test]
async fn google_live_smoke_for_aura_managed_model() {
    dotenvy::dotenv().ok();
    let Some(google_api_key) = std::env::var("GOOGLE_API_KEY")
        .ok()
        .filter(|value| !value.trim().is_empty())
    else {
        eprintln!("skipping Google live smoke test because GOOGLE_API_KEY is missing");
        return;
    };

    let cookie_secret = "test-cookie-secret";
    let jwt = test_jwt(cookie_secret, "user-google-smoke");
    let (billing_url, _billing_handle) = start_mock_billing().await;

    let mut state = test_state(cookie_secret, billing_url, "unused".to_string(), None, None);
    state.google_api_key = Some(google_api_key);
    let app = router::create_router().with_state(state);
    let req = Request::builder()
        .method("POST")
        .uri("/v1/messages")
        .header(header::AUTHORIZATION, format!("Bearer {jwt}"))
        .header(header::CONTENT_TYPE, "application/json")
        .body(Body::from(
            json!({
                "model": "aura-gemini-2-5-flash",
                "max_tokens": 32,
                "temperature": 0,
                "messages": [
                    {
                        "role": "user",
                        "content": [
                            {
                                "type": "text",
                                "text": "Reply with exactly GOOGLE_OK and nothing else."
                            }
                        ]
                    }
                ]
            })
            .to_string(),
        ))
        .unwrap();

    let resp = app.oneshot(req).await.unwrap();
    assert_eq!(resp.status(), StatusCode::OK);

    let bytes = axum::body::to_bytes(resp.into_body(), usize::MAX)
        .await
        .expect("response bytes");
    let response: serde_json::Value =
        serde_json::from_slice(&bytes).expect("normalized anthropic response");
    assert_eq!(response["model"], "aura-gemini-2-5-flash");
    let text = response["content"]
        .as_array()
        .and_then(|blocks| {
            blocks.iter().find_map(|block| {
                (block.get("type").and_then(|v| v.as_str()) == Some("text"))
                    .then(|| block.get("text").and_then(|v| v.as_str()))
                    .flatten()
            })
        })
        .unwrap_or_default();
    assert!(
        text.contains("GOOGLE_OK"),
        "expected live Google response to contain GOOGLE_OK, got: {text}"
    );
    assert!(
        response["usage"]["input_tokens"]
            .as_u64()
            .unwrap_or_default()
            > 0,
        "expected Google input token count to be populated: {response}"
    );
}
