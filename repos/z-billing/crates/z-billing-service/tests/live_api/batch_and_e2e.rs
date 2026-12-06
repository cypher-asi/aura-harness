//! Batch usage and the full end-to-end flow.

use super::*;

// ============================================================================
// Batch Usage
// ============================================================================

#[tokio::test]
#[ignore = "needs a running z-billing service at Z_BILLING_URL"]
async fn live_batch_usage() {
    let client = Client::new();
    let base_url = get_base_url();
    let user_id = generate_test_user_id();
    let auth = user_auth_header(&user_id);
    let service_api_key =
        std::env::var("Z_BILLING_SERVICE_KEY").unwrap_or_else(|_| "test-service-key".to_string());

    // Setup account
    client
        .post(format!("{base_url}/v1/accounts"))
        .header("Authorization", &auth)
        .json(&json!({}))
        .send()
        .await
        .unwrap();
    client
        .post(format!("{base_url}/v1/credits/add"))
        .json(&json!({
            "user_id": user_id,
            "amount_cents": 100_000,
            "reason": "Batch test funding"
        }))
        .send()
        .await
        .unwrap();
    println!("Account created and funded");

    // Batch usage
    let response = client
        .post(format!("{base_url}/v1/usage/batch"))
        .header("X-API-Key", &service_api_key)
        .header("X-Service-Name", "aura-runtime")
        .json(&json!({
            "events": [
                {
                    "event_id": format!("batch-{}", Uuid::new_v4()),
                    "user_id": user_id,
                    "metric": {
                        "type": "compute",
                        "cpu_hours": 1.0,
                        "memory_gb_hours": 2.0
                    }
                },
                {
                    "event_id": format!("batch-{}", Uuid::new_v4()),
                    "user_id": user_id,
                    "metric": {
                        "type": "api_calls",
                        "endpoint": "/v1/sessions",
                        "count": 100
                    }
                },
                {
                    "event_id": format!("batch-{}", Uuid::new_v4()),
                    "user_id": user_id,
                    "metric": {
                        "type": "llm_tokens",
                        "provider": "openai",
                        "model": "gpt-4o",
                        "input_tokens": 1000,
                        "output_tokens": 500
                    }
                }
            ]
        }))
        .send()
        .await
        .expect("Failed to send batch");

    assert!(
        response.status().is_success(),
        "Batch failed: {}",
        response.text().await.unwrap()
    );
    let body: serde_json::Value = response.json().await.unwrap();
    println!(
        "Batch result: processed={}, failed={}",
        body["processed"], body["failed"]
    );
    assert_eq!(body["processed"], 3);
    assert_eq!(body["failed"], 0);

    println!("\n✓ Batch usage test passed!");
}

// ============================================================================
// Full End-to-End Flow
// ============================================================================

#[tokio::test]
#[ignore = "needs a running z-billing service at Z_BILLING_URL"]
#[allow(
    clippy::too_many_lines,
    clippy::cast_precision_loss,
    reason = "a scripted end-to-end walk that prints cents as dollars"
)]
async fn live_full_e2e_flow() {
    let client = Client::new();
    let base_url = get_base_url();
    let user_id = generate_test_user_id();
    let auth = user_auth_header(&user_id);
    let service_api_key =
        std::env::var("Z_BILLING_SERVICE_KEY").unwrap_or_else(|_| "test-service-key".to_string());

    println!("=== Z-Billing E2E Test ===");
    println!("Base URL: {base_url}");
    println!("Test User: {user_id}");
    println!();

    // Health check
    let response = client
        .get(format!("{base_url}/health"))
        .send()
        .await
        .unwrap();
    assert!(response.status().is_success(), "Service not healthy!");
    println!("✓ Service is healthy");

    // Create account
    let response = client
        .post(format!("{base_url}/v1/accounts"))
        .header("Authorization", &auth)
        .json(&json!({}))
        .send()
        .await
        .unwrap();
    assert!(response.status().is_success());
    println!("✓ Account created");

    // Fund account
    client
        .post(format!("{base_url}/v1/credits/add"))
        .json(&json!({
            "user_id": user_id,
            "amount_cents": 25000,
            "reason": "E2E test - initial funding"
        }))
        .send()
        .await
        .unwrap();
    println!("✓ Account funded with $250.00");

    // Configure auto-refill
    let response = client
        .post(format!("{base_url}/v1/credits/auto-refill"))
        .header("Authorization", &auth)
        .json(&json!({
            "enabled": true,
            "trigger_below_cents": 1000,
            "refill_amount_cents": 5000
        }))
        .send()
        .await
        .unwrap();
    assert!(response.status().is_success());
    println!("✓ Auto-refill configured");

    // Simulate agent session usage
    for i in 1..=3 {
        let event_id = format!("e2e-session-{i}-{}", Uuid::new_v4());
        let response = client
            .post(format!("{base_url}/v1/usage"))
            .header("X-API-Key", &service_api_key)
            .header("X-Service-Name", "aura-runtime")
            .json(&json!({
                "event_id": event_id,
                "user_id": user_id,
                "metric": {
                    "type": "llm_tokens",
                    "provider": "anthropic",
                    "model": "claude-3-5-sonnet",
                    "input_tokens": 2000 * i,
                    "output_tokens": 1000 * i
                }
            }))
            .send()
            .await
            .unwrap();
        let body: serde_json::Value = response.json().await.unwrap();
        println!(
            "  Session {i}: cost={} cents, balance={} cents",
            body["cost_cents"], body["balance_cents"]
        );
    }
    println!("✓ Simulated 3 agent sessions");

    // Get final state
    let response = client
        .get(format!("{base_url}/v1/accounts/me"))
        .header("Authorization", &auth)
        .send()
        .await
        .unwrap();
    let account: serde_json::Value = response.json().await.unwrap();

    let response = client
        .get(format!("{base_url}/v1/credits/transactions?limit=10"))
        .header("Authorization", &auth)
        .send()
        .await
        .unwrap();
    let txns: serde_json::Value = response.json().await.unwrap();
    let txn_count = txns["transactions"].as_array().unwrap().len();

    println!();
    println!("=== Final State ===");
    println!(
        "Balance: {} cents (${:.2})",
        account["balance_cents"],
        account["balance_cents"].as_i64().unwrap_or(0) as f64 / 100.0
    );
    println!("Plan: {}", account["plan"]);
    println!("Transactions: {txn_count}");

    // Cleanup - delete account
    client
        .delete(format!("{base_url}/v1/accounts/me"))
        .header("Authorization", &auth)
        .send()
        .await
        .unwrap();
    println!();
    println!("✓ Account deleted (cleanup)");
    println!("\n=== E2E Test Complete ===");
}
