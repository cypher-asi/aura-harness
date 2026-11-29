
//! Provider key resolution and request-control tests.

use super::*;

#[test]
fn xai_requires_platform_key() {
    let state = test_state(
        "test-cookie-secret",
        "http://billing.test".to_string(),
        "anthropic-unused".to_string(),
        None,
        None,
    );

    let error =
        super::resolve_provider_api_key(&state, aura_gateway_proxy::providers::Provider::Xai)
            .expect_err("Grok should require Aura's platform xAI key");

    assert_eq!(
        error.to_string(),
        "Bad request: xAI provider not configured"
    );
}

#[test]
fn xai_uses_platform_key() {
    let mut state = test_state(
        "test-cookie-secret",
        "http://billing.test".to_string(),
        "anthropic-unused".to_string(),
        None,
        None,
    );
    state.xai_api_key = Some("platform-xai-key".to_string());

    let key = super::resolve_provider_api_key(&state, aura_gateway_proxy::providers::Provider::Xai)
        .expect("platform xAI key should configure provider");

    assert_eq!(key, "platform-xai-key");
}

#[test]
fn moonshot_requires_and_uses_platform_key() {
    let mut state = test_state(
        "test-cookie-secret",
        "http://billing.test".to_string(),
        "anthropic-unused".to_string(),
        None,
        None,
    );
    let error =
        super::resolve_provider_api_key(&state, aura_gateway_proxy::providers::Provider::Moonshot)
            .expect_err("Kimi K3 should require Aura's platform Moonshot key");
    assert_eq!(
        error.to_string(),
        "Bad request: Moonshot provider not configured"
    );

    state.moonshot_api_key = Some("platform-moonshot-key".to_string());
    let key =
        super::resolve_provider_api_key(&state, aura_gateway_proxy::providers::Provider::Moonshot)
            .expect("platform Moonshot key should configure provider");
    assert_eq!(key, "platform-moonshot-key");
}

#[test]
fn openai_provider_request_controls_forward_threaded_cache_key() {
    let session = aura_gateway_proxy::storage::SessionContext {
        session_id: Some("session-ignored".to_string()),
        project_agent_id: Some("agent-a".to_string()),
        project_id: Some("project-a".to_string()),
        org_id: Some("org-a".to_string()),
        prompt_cache_key: Some("instance:abc-123".to_string()),
    };
    let mut upstream = json!({
        "model": "gpt-5.5",
        "messages": []
    });
    let mut upstream_headers = reqwest::header::HeaderMap::new();

    super::apply_provider_request_controls(
        aura_gateway_proxy::providers::Provider::OpenAi,
        aura_gateway_proxy::providers::OpenAiApi::ChatCompletions,
        &mut upstream_headers,
        &mut upstream,
        Some(&session),
    );

    // The router forwards the harness-supplied key verbatim and never
    // synthesizes its own org/project/agent/model key.
    assert_eq!(upstream["prompt_cache_key"], "instance:abc-123");
    assert!(upstream.get("prompt_cache_retention").is_none());
}

#[test]
fn moonshot_provider_controls_forward_threaded_cache_key() {
    let session = aura_gateway_proxy::storage::SessionContext {
        prompt_cache_key: Some("instance:kimi-123".to_string()),
        ..Default::default()
    };
    let mut upstream = json!({ "model": "kimi-k3", "messages": [] });
    let mut upstream_headers = reqwest::header::HeaderMap::new();

    super::apply_provider_request_controls(
        aura_gateway_proxy::providers::Provider::Moonshot,
        aura_gateway_proxy::providers::OpenAiApi::ChatCompletions,
        &mut upstream_headers,
        &mut upstream,
        Some(&session),
    );

    assert_eq!(upstream["prompt_cache_key"], "instance:kimi-123");
    assert!(upstream.get("prompt_cache_options").is_none());
    assert!(upstream.get("prompt_cache_retention").is_none());
}

#[test]
fn gpt_5_6_provider_controls_use_the_new_cache_ttl() {
    let session = aura_gateway_proxy::storage::SessionContext {
        prompt_cache_key: Some("instance:abc-123".to_string()),
        ..Default::default()
    };
    let mut upstream = json!({
        "model": "gpt-5.6-terra",
        "input": [],
        "prompt_cache_retention": "24h"
    });
    let mut upstream_headers = reqwest::header::HeaderMap::new();

    super::apply_provider_request_controls(
        aura_gateway_proxy::providers::Provider::OpenAi,
        aura_gateway_proxy::providers::OpenAiApi::Responses,
        &mut upstream_headers,
        &mut upstream,
        Some(&session),
    );

    assert_eq!(upstream["prompt_cache_key"], "instance:abc-123");
    assert_eq!(upstream["prompt_cache_options"]["ttl"], "30m");
    assert!(upstream.get("prompt_cache_retention").is_none());
}

#[test]
fn gpt_6_provider_controls_use_the_30_minute_cache_ttl() {
    let session = aura_gateway_proxy::storage::SessionContext {
        prompt_cache_key: Some("instance:gpt6-123".to_string()),
        ..Default::default()
    };
    let mut upstream = json!({
        "model": "gpt-6-sol",
        "input": [],
        "prompt_cache_retention": "24h"
    });
    let mut upstream_headers = reqwest::header::HeaderMap::new();

    super::apply_provider_request_controls(
        aura_gateway_proxy::providers::Provider::OpenAi,
        aura_gateway_proxy::providers::OpenAiApi::Responses,
        &mut upstream_headers,
        &mut upstream,
        Some(&session),
    );

    assert_eq!(upstream["prompt_cache_key"], "instance:gpt6-123");
    assert_eq!(upstream["prompt_cache_options"]["ttl"], "30m");
    assert!(upstream.get("prompt_cache_retention").is_none());
}

#[test]
fn openai_provider_request_controls_skip_when_no_threaded_key() {
    let session = aura_gateway_proxy::storage::SessionContext {
        session_id: Some("sess".to_string()),
        project_agent_id: Some("agent-a".to_string()),
        project_id: Some("project-a".to_string()),
        org_id: Some("org-a".to_string()),
        prompt_cache_key: None,
    };
    let mut upstream = json!({ "model": "gpt-5.5", "messages": [] });
    let mut upstream_headers = reqwest::header::HeaderMap::new();

    super::apply_provider_request_controls(
        aura_gateway_proxy::providers::Provider::OpenAi,
        aura_gateway_proxy::providers::OpenAiApi::ChatCompletions,
        &mut upstream_headers,
        &mut upstream,
        Some(&session),
    );

    // No threaded key means no prompt caching (and crucially, no
    // router-built oversized key that OpenAI would reject).
    assert!(upstream.get("prompt_cache_key").is_none());
}

#[test]
fn xai_provider_request_controls_forward_threaded_cache_key() {
    let session = aura_gateway_proxy::storage::SessionContext {
        prompt_cache_key: Some("instance:abc-123".to_string()),
        ..Default::default()
    };

    let mut chat_headers = reqwest::header::HeaderMap::new();
    let mut chat_upstream = json!({ "model": "grok-4.5", "messages": [] });
    super::apply_provider_request_controls(
        aura_gateway_proxy::providers::Provider::Xai,
        aura_gateway_proxy::providers::OpenAiApi::ChatCompletions,
        &mut chat_headers,
        &mut chat_upstream,
        Some(&session),
    );
    assert_eq!(
        chat_headers
            .get("x-grok-conv-id")
            .and_then(|value| value.to_str().ok()),
        Some("instance:abc-123")
    );
    assert!(chat_upstream.get("prompt_cache_key").is_none());

    let mut responses_headers = reqwest::header::HeaderMap::new();
    let mut responses_upstream = json!({ "model": "grok-4.5", "input": [] });
    super::apply_provider_request_controls(
        aura_gateway_proxy::providers::Provider::Xai,
        aura_gateway_proxy::providers::OpenAiApi::Responses,
        &mut responses_headers,
        &mut responses_upstream,
        Some(&session),
    );
    assert!(responses_headers.get("x-grok-conv-id").is_none());
    assert_eq!(responses_upstream["prompt_cache_key"], "instance:abc-123");
}

#[test]
fn provider_request_controls_skip_non_openai() {
    let session = aura_gateway_proxy::storage::SessionContext {
        prompt_cache_key: Some("instance:abc-123".to_string()),
        ..Default::default()
    };
    let mut upstream = json!({ "model": "claude", "messages": [] });
    let mut upstream_headers = reqwest::header::HeaderMap::new();

    super::apply_provider_request_controls(
        aura_gateway_proxy::providers::Provider::Anthropic,
        aura_gateway_proxy::providers::OpenAiApi::ChatCompletions,
        &mut upstream_headers,
        &mut upstream,
        Some(&session),
    );

    assert!(upstream.get("prompt_cache_key").is_none());
}
