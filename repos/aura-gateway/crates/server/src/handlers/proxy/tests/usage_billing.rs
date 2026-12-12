//! Usage cost reporting tests.

use super::*;

#[tokio::test]
async fn reports_deepseek_cache_aware_usage_cost_to_billing() {
    let cookie_secret = "test-cookie-secret";
    let (billing_url, recorded_requests, _billing_handle) = start_recording_billing(json!({
        "sufficient": true,
        "balance_cents": 1_000_000,
        "required_cents": 1,
    }))
    .await;
    let state = test_state(cookie_secret, billing_url, "unused".to_string(), None, None);

    super::spawn_post_request_tasks(
        &state,
        &test_auth("user-deepseek-billing"),
        None,
        None,
        None,
        "deepseek",
        "deepseek-v4-flash",
        billing::UsageCostInput {
            input_tokens: 1_000_000,
            output_tokens: 500_000,
            cache_read_input_tokens: 1_000_000,
            ..billing::UsageCostInput::default()
        },
        None,
        None,
        123,
        "test-event-deepseek".to_string(),
    );

    for _ in 0..20 {
        if !recorded_requests.lock().unwrap().is_empty() {
            break;
        }
        tokio::time::sleep(std::time::Duration::from_millis(25)).await;
    }

    let requests = recorded_requests.lock().unwrap();
    assert_eq!(requests.len(), 1);
    assert_eq!(requests[0]["user_id"], "user-deepseek-billing");
    assert_eq!(requests[0]["cost_cents"], 17);
    assert_eq!(requests[0]["metric"]["provider"], "deepseek");
    assert_eq!(requests[0]["metric"]["model"], "deepseek-v4-flash");
    assert_eq!(requests[0]["metric"]["input_tokens"], 1_000_000);
    assert_eq!(requests[0]["metric"]["output_tokens"], 500_000);
    assert_eq!(
        requests[0]["metadata"]["cost_observability"]["estimated_provider_cost_microusd"],
        142_800
    );
}

#[tokio::test]
async fn reports_fireworks_kimi_cache_aware_usage_cost_to_billing() {
    let cookie_secret = "test-cookie-secret";
    let (billing_url, recorded_requests, _billing_handle) = start_recording_billing(json!({
        "sufficient": true,
        "balance_cents": 1_000_000,
        "required_cents": 1,
    }))
    .await;
    let state = test_state(cookie_secret, billing_url, "unused".to_string(), None, None);

    super::spawn_post_request_tasks(
        &state,
        &test_auth("user-fireworks-kimi-billing"),
        None,
        None,
        None,
        "fireworks",
        "aura-kimi-k3",
        billing::UsageCostInput {
            input_tokens: 1_000_000,
            output_tokens: 500_000,
            cache_read_input_tokens: 400_000,
            ..billing::UsageCostInput::default()
        },
        None,
        None,
        123,
        "test-event-fireworks-kimi".to_string(),
    );

    for _ in 0..20 {
        if !recorded_requests.lock().unwrap().is_empty() {
            break;
        }
        tokio::time::sleep(std::time::Duration::from_millis(25)).await;
    }

    let requests = recorded_requests.lock().unwrap();
    assert_eq!(requests.len(), 1);
    assert_eq!(requests[0]["cost_cents"], 1130);
    assert_eq!(requests[0]["metric"]["provider"], "fireworks");
    assert_eq!(requests[0]["metric"]["model"], "aura-kimi-k3");
    assert_eq!(requests[0]["metric"]["input_tokens"], 1_000_000);
    assert_eq!(requests[0]["metric"]["output_tokens"], 500_000);
}

#[tokio::test]
async fn reports_openai_cache_aware_usage_cost_to_billing() {
    let cookie_secret = "test-cookie-secret";
    let (billing_url, recorded_requests, _billing_handle) = start_recording_billing(json!({
        "sufficient": true,
        "balance_cents": 1_000_000,
        "required_cents": 1,
    }))
    .await;
    let state = test_state(cookie_secret, billing_url, "unused".to_string(), None, None);

    super::spawn_post_request_tasks(
        &state,
        &test_auth("user-openai-billing"),
        Some("org-openai"),
        Some("project-openai"),
        None,
        "openai",
        "aura-gpt-5-5",
        billing::UsageCostInput {
            input_tokens: 1_000_000,
            output_tokens: 500_000,
            cache_read_input_tokens: 1_000_000,
            ..billing::UsageCostInput::default()
        },
        None,
        None,
        123,
        "test-event-openai".to_string(),
    );

    for _ in 0..20 {
        if !recorded_requests.lock().unwrap().is_empty() {
            break;
        }
        tokio::time::sleep(std::time::Duration::from_millis(25)).await;
    }

    let requests = recorded_requests.lock().unwrap();
    assert_eq!(requests.len(), 1);
    assert_eq!(requests[0]["user_id"], "user-openai-billing");
    // GPT-5.5's 1M-token prompt uses the published long-context step.
    assert_eq!(requests[0]["cost_cents"], 2820);
    assert_eq!(requests[0]["metric"]["provider"], "openai");
    assert_eq!(requests[0]["metric"]["model"], "aura-gpt-5-5");
    assert_eq!(requests[0]["metric"]["input_tokens"], 1_000_000);
    assert_eq!(requests[0]["metric"]["output_tokens"], 500_000);
}

#[tokio::test]
async fn reports_anthropic_provider_cost_details_to_billing() {
    let cookie_secret = "test-cookie-secret";
    let (billing_url, recorded_requests, _billing_handle) = start_recording_billing(json!({
        "sufficient": true,
        "balance_cents": 1_000_000,
        "required_cents": 1,
    }))
    .await;
    let state = test_state(cookie_secret, billing_url, "unused".to_string(), None, None);

    super::spawn_post_request_tasks(
        &state,
        &test_auth("user-anthropic-billing"),
        Some("org-anthropic"),
        Some("project-anthropic"),
        None,
        "anthropic",
        "claude-sonnet-5",
        billing::UsageCostInput {
            input_tokens: 100_000,
            output_tokens: 10_000,
            cache_creation_input_tokens: 300_000,
            cache_creation_5m_input_tokens: 200_000,
            cache_creation_1h_input_tokens: 100_000,
            cache_read_input_tokens: 500_000,
            web_search_requests: 2,
            web_fetch_requests: 1,
            code_execution_requests: 4,
            service_tier: Some("standard".to_string()),
            inference_geo: Some("us".to_string()),
            speed: Some("standard".to_string()),
        },
        None,
        None,
        123,
        "test-event-anthropic".to_string(),
    );

    for _ in 0..20 {
        if !recorded_requests.lock().unwrap().is_empty() {
            break;
        }
        tokio::time::sleep(std::time::Duration::from_millis(25)).await;
    }

    let expected = billing::estimate_usage_cost(
        "anthropic",
        "claude-sonnet-5",
        &billing::UsageCostInput {
            input_tokens: 100_000,
            output_tokens: 10_000,
            cache_creation_input_tokens: 300_000,
            cache_creation_5m_input_tokens: 200_000,
            cache_creation_1h_input_tokens: 100_000,
            cache_read_input_tokens: 500_000,
            web_search_requests: 2,
            web_fetch_requests: 1,
            code_execution_requests: 4,
            service_tier: Some("standard".to_string()),
            inference_geo: Some("us".to_string()),
            speed: Some("standard".to_string()),
        },
    )
    .unwrap();
    let requests = recorded_requests.lock().unwrap();
    assert_eq!(requests.len(), 1);
    assert_eq!(requests[0]["cost_cents"], expected.billed_cost_cents);
    assert_eq!(requests[0]["metadata"]["org_id"], "org-anthropic");
    assert_eq!(
        requests[0]["metadata"]["cost_observability"]["estimated_provider_cost_microusd"],
        expected.provider_cost_microusd
    );
    assert_eq!(
        requests[0]["metadata"]["cost_observability"]["cache_creation_1h_input_tokens"],
        100_000
    );
    assert_eq!(
        requests[0]["metadata"]["cost_observability"]["web_search_requests"],
        2
    );
    assert_eq!(
        requests[0]["metadata"]["cost_observability"]["code_execution_requests"],
        4
    );
}

#[tokio::test]
async fn reports_provider_reported_usage_cost_to_billing() {
    let cookie_secret = "test-cookie-secret";
    let (billing_url, recorded_requests, _billing_handle) = start_recording_billing(json!({
        "sufficient": true,
        "balance_cents": 1_000_000,
        "required_cents": 1,
    }))
    .await;
    let state = test_state(cookie_secret, billing_url, "unused".to_string(), None, None);

    super::spawn_post_request_tasks(
        &state,
        &test_auth("user-xai-billing"),
        None,
        None,
        None,
        "xai",
        "aura-grok-4-3",
        billing::UsageCostInput {
            input_tokens: 10,
            output_tokens: 2,
            ..billing::UsageCostInput::default()
        },
        Some(3),
        Some(25_000),
        123,
        "test-event-xai".to_string(),
    );

    for _ in 0..20 {
        if !recorded_requests.lock().unwrap().is_empty() {
            break;
        }
        tokio::time::sleep(std::time::Duration::from_millis(25)).await;
    }

    let requests = recorded_requests.lock().unwrap();
    assert_eq!(requests.len(), 1);
    assert_eq!(requests[0]["user_id"], "user-xai-billing");
    assert_eq!(requests[0]["cost_cents"], 3);
    assert_eq!(requests[0]["metric"]["provider"], "xai");
    assert_eq!(requests[0]["metric"]["model"], "aura-grok-4-3");
    assert_eq!(
        requests[0]["metadata"]["cost_observability"]["estimate_source"],
        "provider_reported"
    );
}
