//! Batch usage and the full end-to-end flow, against a live service.

use serde_json::json;

use super::Live;

#[tokio::test]
#[ignore = "needs a running z-billing service at Z_BILLING_URL"]
async fn live_batch_usage() {
    let live = Live::new();
    live.funded_account(100_000).await;
    let events = [
        json!({ "type": "compute", "cpu_hours": 1.0, "memory_gb_hours": 2.0 }),
        json!({ "type": "api_calls", "endpoint": "/v1/sessions", "count": 100 }),
        json!({ "type": "llm_tokens", "provider": "openai", "model": "gpt-4o",
                "input_tokens": 1000, "output_tokens": 500 }),
    ]
    .iter()
    .map(|metric| live.usage(metric))
    .collect::<Vec<_>>();
    let body = live
        .service_post("/v1/usage/batch", &json!({ "events": events }))
        .await;
    assert_eq!(body["processed"], 3);
    assert_eq!(body["failed"], 0);
}

#[tokio::test]
#[ignore = "needs a running z-billing service at Z_BILLING_URL"]
async fn live_full_e2e_flow() {
    let live = Live::new();
    Live::ok(live.client.get(format!("{}/health", live.base_url))).await;
    live.funded_account(25_000).await;
    let refill =
        json!({ "enabled": true, "trigger_below_cents": 1000, "refill_amount_cents": 5000 });
    live.user_post("/v1/credits/auto-refill", &refill).await;
    for i in 1..=3 {
        let metric = json!({ "type": "llm_tokens", "provider": "anthropic", "model": "claude-3-5-sonnet",
                             "input_tokens": 2000 * i, "output_tokens": 1000 * i });
        let body = live.service_post("/v1/usage", &live.usage(&metric)).await;
        println!(
            "Session {i}: cost={} balance={}",
            body["cost_cents"], body["balance_cents"]
        );
    }
    let account = live.user_get("/v1/accounts/me").await;
    let transactions = live.user_get("/v1/credits/transactions?limit=10").await;
    println!("Balance: {}", account["balance_formatted"]);
    println!(
        "Transactions: {}",
        transactions["transactions"].as_array().map_or(0, Vec::len)
    );
    // The account has history now, so it stays (DELETE gives 409).
}
