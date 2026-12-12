//! `POST /v1/usage` refusing a cost below zero or over the per-request maximum.

use super::create_funded_account;
use crate::common::TestHarness;
use serde_json::json;
use z_billing_service::config::DEFAULT_MAX_USAGE_COST_CENTS as MAX;
use z_billing_store::Store;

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
        .add_header("x-service-name", "aura-gateway")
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
