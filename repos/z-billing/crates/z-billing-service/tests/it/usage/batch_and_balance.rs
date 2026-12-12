//! Batch usage, balance checks and quotes.

use super::*;

// ============================================================================
// Batch Usage
// ============================================================================

#[tokio::test]
async fn report_usage_batch_success() {
    let harness = TestHarness::new();
    create_funded_account(&harness, 50000).await;

    let response = harness
        .server
        .post("/v1/usage/batch")
        .add_header("x-api-key", &harness.service_api_key)
        .add_header("x-service-name", "aura-runtime")
        .json(&json!({
            "events": [
                {
                    "event_id": "evt_batch_001",
                    "user_id": harness.test_user_id.to_string(),
                    "metric": {
                        "type": "compute",
                        "cpu_hours": 1.0,
                        "memory_gb_hours": 2.0
                    }
                },
                {
                    "event_id": "evt_batch_002",
                    "user_id": harness.test_user_id.to_string(),
                    "metric": {
                        "type": "compute",
                        "cpu_hours": 0.5,
                        "memory_gb_hours": 1.0
                    }
                }
            ]
        }))
        .await;

    response.assert_status_ok();
    let body: serde_json::Value = response.json();
    assert_eq!(body["processed"], 2);
    assert_eq!(body["failed"], 0);
}

// ============================================================================
// Check Balance
// ============================================================================

#[tokio::test]
async fn check_balance_sufficient() {
    let harness = TestHarness::new();
    create_funded_account(&harness, 10000).await;

    let response = harness
        .server
        .post("/v1/usage/check")
        .add_header("x-api-key", &harness.service_api_key)
        .add_header("x-service-name", "aura-runtime")
        .json(&json!({
            "user_id": harness.test_user_id.to_string(),
            "required_cents": 1000
        }))
        .await;

    response.assert_status_ok();
    let body: serde_json::Value = response.json();
    assert_eq!(body["sufficient"], true);
    assert_eq!(body["balance_cents"], 10000);
}

#[tokio::test]
async fn check_balance_insufficient() {
    let harness = TestHarness::new();
    create_funded_account(&harness, 500).await;

    let response = harness
        .server
        .post("/v1/usage/check")
        .add_header("x-api-key", &harness.service_api_key)
        .add_header("x-service-name", "aura-runtime")
        .json(&json!({
            "user_id": harness.test_user_id.to_string(),
            "required_cents": 1000
        }))
        .await;

    response.assert_status_ok();
    let body: serde_json::Value = response.json();
    assert_eq!(body["sufficient"], false);
    assert_eq!(body["balance_cents"], 500);
}

#[tokio::test]
async fn quote_usage_calculates_llm_cost_without_account_mutation() {
    let harness = TestHarness::new();

    let response = harness
        .server
        .post("/v1/usage/quote")
        .add_header("x-api-key", &harness.service_api_key)
        .add_header("x-service-name", "aura-os-server")
        .json(&json!({
            "metric": {
                "type": "llm_tokens",
                "provider": "openai",
                "model": "aura-gpt-5-4",
                "input_tokens": 1_000_000,
                "output_tokens": 1_000_000
            }
        }))
        .await;

    response.assert_status_ok();
    let body: serde_json::Value = response.json();
    // 1M input tokens crosses GPT-5.4's 272K long-context threshold: 2x
    // input and 1.5x output, $5/M and $22.50/M, then the 20% LLM markup:
    // 600 (1M in) + 2_700 (1M out).
    assert_eq!(body["cost_cents"], 3_300);
    assert_eq!(body["currency"], "USD_CENTS");
    assert!(harness
        .store
        .get_account(&harness.test_user_id)
        .await
        .unwrap()
        .is_none());
}

#[tokio::test]
async fn quote_usage_calculates_cheaper_xai_grok_build_cost() {
    let harness = TestHarness::new();

    let response = harness
        .server
        .post("/v1/usage/quote")
        .add_header("x-api-key", &harness.service_api_key)
        .add_header("x-service-name", "aura-gateway")
        .json(&json!({
            "metric": {
                "type": "llm_tokens",
                "provider": "xai",
                "model": "aura-grok-build-0-1",
                "input_tokens": 1_000_000,
                "output_tokens": 500_000
            }
        }))
        .await;

    response.assert_status_ok();
    let body: serde_json::Value = response.json();
    // 1M input tokens crosses Grok's 200K long-context threshold, which
    // doubles Grok Build's $1/M and $2/M; with the 20% LLM markup that is
    // 240 and 480 credits/M: 240 (1M in) + 240 (500K out).
    assert_eq!(body["cost_cents"], 480);
    assert_eq!(body["currency"], "USD_CENTS");
    assert!(harness
        .store
        .get_account(&harness.test_user_id)
        .await
        .unwrap()
        .is_none());
}

#[tokio::test]
async fn report_usage_rejects_an_empty_or_huge_event_id() {
    let harness = TestHarness::new();
    create_funded_account(&harness, 1000).await;
    for event_id in [String::new(), "x".repeat(257)] {
        harness
            .server
            .post("/v1/usage")
            .add_header("x-api-key", harness.service_api_key.clone())
            .json(&json!({
                "event_id": event_id,
                "user_id": harness.test_user_id.to_string(),
                "cost_cents": 1,
                "metric": { "type": "api_calls", "endpoint": "/x", "count": 1 }
            }))
            .await
            .assert_status_bad_request();
    }
    let account = harness.store_account(&harness.test_user_id).await;
    assert_eq!(account.balance_cents, 1000);
}
