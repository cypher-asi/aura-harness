//! Usage reporting integration tests.

use crate::common::TestHarness;
use serde_json::json;
use z_billing_core::{LlmProvider, Plan, Subscription, SubscriptionStatus, UsageMetric};
use z_billing_service::config::DEFAULT_MAX_USAGE_COST_CENTS as MAX;
use z_billing_store::Store;

// ============================================================================
// Helper to create a funded account
// ============================================================================

async fn create_funded_account(harness: &TestHarness, balance_cents: i64) {
    // Create account
    harness
        .server
        .post("/v1/accounts")
        .add_header("authorization", harness.user_auth_header())
        .json(&json!({}))
        .await
        .assert_status_ok();

    // Add credits (requires admin auth)
    if balance_cents > 0 {
        harness
            .server
            .post("/v1/credits/add")
            .add_header("x-admin-key", harness.admin_key_header())
            .json(&json!({
                "user_id": harness.test_user_id.to_string(),
                "amount_cents": balance_cents,
                "reason": "Test funding"
            }))
            .await
            .assert_status_ok();
    }
}

async fn set_plan(harness: &TestHarness, plan: Plan) {
    let mut account = harness
        .store
        .get_account(&harness.test_user_id)
        .await
        .expect("Failed to load account")
        .expect("Account should exist");
    let now = chrono::Utc::now();
    account.subscription = Some(Subscription {
        plan,
        status: SubscriptionStatus::Active,
        current_period_start: now,
        current_period_end: now + chrono::Duration::days(30),
        lago_subscription_id: "test-subscription".to_string(),
        stripe_subscription_id: None,
        created_at: now,
    });
    harness
        .store
        .put_account(&account)
        .await
        .expect("Failed to update account plan");
}

// ============================================================================
// Report Usage
// ============================================================================

#[tokio::test]
async fn report_llm_usage_success() {
    let harness = TestHarness::new();
    create_funded_account(&harness, 10000).await;

    let response = harness
        .server
        .post("/v1/usage")
        .add_header("x-api-key", &harness.service_api_key)
        .add_header("x-service-name", "aura-runtime")
        .json(&json!({
            "event_id": "evt_test_001",
            "user_id": harness.test_user_id.to_string(),
            "metric": {
                "type": "llm_tokens",
                "provider": "anthropic",
                "model": "claude-3-5-sonnet",
                "input_tokens": 1000,
                "output_tokens": 500
            }
        }))
        .await;

    response.assert_status_ok();
    let body: serde_json::Value = response.json();
    assert_eq!(body["success"], true);
    assert!(body["cost_cents"].as_i64().unwrap() > 0);
    assert!(body["balance_cents"].as_i64().unwrap() < 10000);
}

#[tokio::test]
async fn report_llm_usage_applies_standard_markup_for_zero_pro_entitlement() {
    let harness = TestHarness::new();
    create_funded_account(&harness, 10000).await;

    let response = harness
        .server
        .post("/v1/usage")
        .add_header("x-api-key", &harness.service_api_key)
        .add_header("x-service-name", "aura-runtime")
        .json(&json!({
            "event_id": "evt_test_pro_markup",
            "user_id": harness.test_user_id.to_string(),
            "metric": {
                "type": "llm_tokens",
                "provider": "anthropic",
                "model": "claude-sonnet-4-6",
                "input_tokens": 10000,
                "output_tokens": 5000
            },
            "zero_pro_user": true
        }))
        .await;

    response.assert_status_ok();
    let body: serde_json::Value = response.json();
    assert_eq!(body["cost_cents"], 12);
    assert_eq!(body["balance_cents"], 9988);
}

#[tokio::test]
async fn report_llm_usage_keeps_twenty_percent_markup_without_zero_pro_entitlement() {
    let harness = TestHarness::new();
    create_funded_account(&harness, 10000).await;
    set_plan(&harness, Plan::Pro).await;

    let response = harness
        .server
        .post("/v1/usage")
        .add_header("x-api-key", &harness.service_api_key)
        .add_header("x-service-name", "aura-runtime")
        .json(&json!({
            "event_id": "evt_test_standard_markup",
            "user_id": harness.test_user_id.to_string(),
            "metric": {
                "type": "llm_tokens",
                "provider": "anthropic",
                "model": "claude-sonnet-4-6",
                "input_tokens": 10000,
                "output_tokens": 5000
            }
        }))
        .await;

    response.assert_status_ok();
    let body: serde_json::Value = response.json();
    assert_eq!(body["cost_cents"], 12);
    assert_eq!(body["balance_cents"], 9988);
}

#[tokio::test]
async fn report_llm_usage_reads_zero_pro_from_metadata_alias() {
    let harness = TestHarness::new();
    create_funded_account(&harness, 10000).await;
    set_plan(&harness, Plan::Standard).await;

    let response = harness
        .server
        .post("/v1/usage")
        .add_header("x-api-key", &harness.service_api_key)
        .add_header("x-service-name", "aura-runtime")
        .json(&json!({
            "event_id": "evt_test_zero_pro_metadata",
            "user_id": harness.test_user_id.to_string(),
            "metric": {
                "type": "llm_tokens",
                "provider": "anthropic",
                "model": "claude-sonnet-4-6",
                "input_tokens": 10000,
                "output_tokens": 5000
            },
            "metadata": {
                "is_zero_pro": true
            }
        }))
        .await;

    response.assert_status_ok();
    let body: serde_json::Value = response.json();
    assert_eq!(body["cost_cents"], 12);
    assert_eq!(body["balance_cents"], 9988);
}

#[tokio::test]
async fn report_xai_llm_usage_uses_grok_rates_and_provider() {
    let harness = TestHarness::new();
    create_funded_account(&harness, 10000).await;

    let response = harness
        .server
        .post("/v1/usage")
        .add_header("x-api-key", &harness.service_api_key)
        .add_header("x-service-name", "aura-router")
        .json(&json!({
            "event_id": "evt_test_xai_grok",
            "user_id": harness.test_user_id.to_string(),
            "metric": {
                "type": "llm_tokens",
                "provider": "xai",
                "model": "aura-grok-4-3",
                "input_tokens": 1_000_000,
                "output_tokens": 500_000
            }
        }))
        .await;

    response.assert_status_ok();
    let body: serde_json::Value = response.json();
    // 1M input tokens crosses Grok's 200K long-context threshold, which
    // doubles both rates: $2.50/M input and $5/M output. The 20% LLM markup
    // makes them 300 and 600 credits/M: 300 (1M in) + 300 (500K out).
    assert_eq!(body["cost_cents"], 600);
    assert_eq!(body["balance_cents"], 9400);

    let event = harness
        .store
        .get_usage_event("evt_test_xai_grok")
        .await
        .expect("load usage event")
        .expect("usage event recorded");
    match event.metric {
        UsageMetric::LlmTokens {
            provider, model, ..
        } => {
            assert_eq!(provider, LlmProvider::Xai);
            assert_eq!(model, "aura-grok-4-3");
        }
        other => panic!("expected LLM usage metric, got {other:?}"),
    }
}

#[tokio::test]
async fn report_moonshot_llm_usage_uses_kimi_k3_rates_and_provider() {
    let harness = TestHarness::new();
    create_funded_account(&harness, 10000).await;

    let response = harness
        .server
        .post("/v1/usage")
        .add_header("x-api-key", &harness.service_api_key)
        .add_header("x-service-name", "aura-router")
        .json(&json!({
            "event_id": "evt_test_moonshot_kimi_k3",
            "user_id": harness.test_user_id.to_string(),
            "metric": {
                "type": "llm_tokens",
                "provider": "moonshot",
                "model": "aura-kimi-k3",
                "input_tokens": 1_000_000,
                "output_tokens": 500_000
            }
        }))
        .await;

    response.assert_status_ok();
    let body: serde_json::Value = response.json();
    // Base K3 cost is 1,050 cents; the standard 20% LLM markup yields 1,260.
    assert_eq!(body["cost_cents"], 1260);
    assert_eq!(body["balance_cents"], 8740);

    let event = harness
        .store
        .get_usage_event("evt_test_moonshot_kimi_k3")
        .await
        .expect("load usage event")
        .expect("usage event recorded");
    match event.metric {
        UsageMetric::LlmTokens {
            provider, model, ..
        } => {
            assert_eq!(provider, LlmProvider::Moonshot);
            assert_eq!(model, "aura-kimi-k3");
        }
        other => panic!("expected LLM usage metric, got {other:?}"),
    }
}

#[tokio::test]
async fn report_compute_usage_success() {
    let harness = TestHarness::new();
    create_funded_account(&harness, 10000).await;

    let response = harness
        .server
        .post("/v1/usage")
        .add_header("x-api-key", &harness.service_api_key)
        .add_header("x-service-name", "aura-runtime")
        .json(&json!({
            "event_id": "evt_test_002",
            "user_id": harness.test_user_id.to_string(),
            "metric": {
                "type": "compute",
                "cpu_hours": 1.5,
                "memory_gb_hours": 3.0
            }
        }))
        .await;

    response.assert_status_ok();
    let body: serde_json::Value = response.json();
    assert_eq!(body["success"], true);
}

#[tokio::test]
async fn report_api_calls_usage_success() {
    let harness = TestHarness::new();
    create_funded_account(&harness, 10000).await;

    let response = harness
        .server
        .post("/v1/usage")
        .add_header("x-api-key", &harness.service_api_key)
        .add_header("x-service-name", "aura-runtime")
        .json(&json!({
            "event_id": "evt_test_003",
            "user_id": harness.test_user_id.to_string(),
            "metric": {
                "type": "api_calls",
                "endpoint": "/v1/chat",
                "count": 5000
            }
        }))
        .await;

    response.assert_status_ok();
}

#[tokio::test]
async fn report_usage_without_api_key_fails() {
    let harness = TestHarness::new();

    let response = harness
        .server
        .post("/v1/usage")
        .json(&json!({
            "event_id": "evt_test_004",
            "user_id": harness.test_user_id.to_string(),
            "metric": {
                "type": "compute",
                "cpu_hours": 1.0,
                "memory_gb_hours": 2.0
            }
        }))
        .await;

    response.assert_status_unauthorized();
}

#[tokio::test]
async fn report_usage_insufficient_credits_fails() {
    let harness = TestHarness::new();
    // Create account with zero balance
    create_funded_account(&harness, 0).await;

    let response = harness
        .server
        .post("/v1/usage")
        .add_header("x-api-key", &harness.service_api_key)
        .add_header("x-service-name", "aura-runtime")
        .json(&json!({
            "event_id": "evt_test_005",
            "user_id": harness.test_user_id.to_string(),
            "metric": {
                "type": "llm_tokens",
                "provider": "anthropic",
                "model": "claude-3-5-sonnet",
                "input_tokens": 10000,
                "output_tokens": 5000
            }
        }))
        .await;

    // Should fail with payment required or similar
    assert!(response.status_code().is_client_error());
    let body: serde_json::Value = response.json();
    assert!(body["error"]["code"]
        .as_str()
        .unwrap()
        .contains("insufficient"));
}

#[tokio::test]
async fn report_usage_duplicate_event_fails() {
    let harness = TestHarness::new();
    create_funded_account(&harness, 10000).await;

    let event_id = "evt_duplicate_test";

    // First event should succeed
    let response = harness
        .server
        .post("/v1/usage")
        .add_header("x-api-key", &harness.service_api_key)
        .add_header("x-service-name", "aura-runtime")
        .json(&json!({
            "event_id": event_id,
            "user_id": harness.test_user_id.to_string(),
            "metric": {
                "type": "compute",
                "cpu_hours": 1.0,
                "memory_gb_hours": 2.0
            }
        }))
        .await;
    response.assert_status_ok();

    // Duplicate event should fail
    let response = harness
        .server
        .post("/v1/usage")
        .add_header("x-api-key", &harness.service_api_key)
        .add_header("x-service-name", "aura-runtime")
        .json(&json!({
            "event_id": event_id,
            "user_id": harness.test_user_id.to_string(),
            "metric": {
                "type": "compute",
                "cpu_hours": 1.0,
                "memory_gb_hours": 2.0
            }
        }))
        .await;

    assert!(response.status_code().is_client_error());
    let body: serde_json::Value = response.json();
    assert!(body["error"]["code"]
        .as_str()
        .unwrap()
        .contains("duplicate"));
}

#[tokio::test]
async fn report_usage_nonexistent_account_creates_account_then_fails_for_insufficient_credits() {
    let harness = TestHarness::new();
    // Don't create an account

    let response = harness
        .server
        .post("/v1/usage")
        .add_header("x-api-key", &harness.service_api_key)
        .add_header("x-service-name", "aura-runtime")
        .json(&json!({
            "event_id": "evt_test_nonexistent",
            "user_id": harness.test_user_id.to_string(),
            "metric": {
                "type": "compute",
                "cpu_hours": 1.0,
                "memory_gb_hours": 2.0
            }
        }))
        .await;

    assert_eq!(response.status_code(), 402);
    let body: serde_json::Value = response.json();
    assert!(body["error"]["code"]
        .as_str()
        .unwrap()
        .contains("insufficient"));
}

// ============================================================================
// Cost bounds
// ============================================================================

/// `POST /v1/usage` debiting `cost_cents`, or z-billing's price when `None`.
async fn charge(
    harness: &TestHarness,
    event_id: &str,
    cost_cents: Option<i64>,
    metric: serde_json::Value,
) -> axum_test::TestResponse {
    let mut body = json!({
        "event_id": event_id,
        "user_id": harness.test_user_id.to_string(),
        "metric": metric,
    });
    if let Some(cost_cents) = cost_cents {
        body["cost_cents"] = json!(cost_cents);
    }
    harness
        .server
        .post("/v1/usage")
        .add_header("x-api-key", &harness.service_api_key)
        .add_header("x-service-name", "aura-router")
        .json(&body)
        .await
}

fn one_call() -> serde_json::Value {
    json!({ "type": "api_calls", "endpoint": "/x", "count": 1 })
}

#[tokio::test]
async fn report_usage_refuses_a_cost_out_of_bounds() {
    let harness = TestHarness::new();
    create_funded_account(&harness, 1_000_000).await;
    for (event_id, cost) in [
        ("evt-over", MAX + 1),
        ("evt-negative", -1),
        ("evt-huge", i64::MAX),
    ] {
        charge(&harness, event_id, Some(cost), one_call())
            .await
            .assert_status_bad_request();
        assert!(harness
            .store
            .get_usage_event(event_id)
            .await
            .unwrap()
            .is_none());
    }
    assert_eq!(harness.balance(&harness.test_user_id).await, 1_000_000);

    let response = charge(&harness, "evt-max", Some(MAX), one_call()).await;
    response.assert_status_ok();
    assert_eq!(
        harness.balance(&harness.test_user_id).await,
        1_000_000 - MAX
    );
}

#[tokio::test]
async fn report_usage_refuses_a_computed_cost_over_the_maximum() {
    let harness = TestHarness::new();
    create_funded_account(&harness, 10_000_000).await;
    // $50 per 1M output tokens, marked up 20%: 60,000 cents.
    let metric = json!({ "type": "llm_tokens", "provider": "anthropic",
        "model": "claude-fable-5-1", "input_tokens": 0, "output_tokens": 10_000_000 });
    charge(&harness, "evt-tokens", None, metric)
        .await
        .assert_status_bad_request();
    assert_eq!(harness.balance(&harness.test_user_id).await, 10_000_000);
}

#[tokio::test]
async fn the_usage_cost_maximum_is_configurable() {
    let config = z_billing_service::ServiceConfig {
        max_usage_cost_cents: 100,
        ..crate::common::test_config()
    };
    let harness = TestHarness::with_config(config);
    create_funded_account(&harness, 1000).await;
    charge(&harness, "evt-101", Some(101), one_call())
        .await
        .assert_status_bad_request();
    charge(&harness, "evt-100", Some(100), one_call())
        .await
        .assert_status_ok();
    assert_eq!(harness.balance(&harness.test_user_id).await, 900);
}

#[tokio::test]
async fn a_batch_event_over_the_maximum_fails_alone() {
    let harness = TestHarness::new();
    create_funded_account(&harness, 1_000_000).await;
    let event = |id: &str, cost: i64| {
        json!({ "event_id": id, "user_id": harness.test_user_id.to_string(),
                "cost_cents": cost, "metric": one_call() })
    };
    let response = harness
        .server
        .post("/v1/usage/batch")
        .add_header("x-api-key", &harness.service_api_key)
        .json(&json!({ "events": [event("evt-ok", 10), event("evt-over", MAX + 1)] }))
        .await;
    response.assert_status_ok();
    let body: serde_json::Value = response.json();
    assert_eq!(body["processed"], 1);
    assert_eq!(body["failed"], 1);
    assert_eq!(body["results"][1]["success"], false);
    assert_eq!(harness.balance(&harness.test_user_id).await, 1_000_000 - 10);
}

mod batch_and_balance;
