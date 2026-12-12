//! Races over real HTTP: grants, debits and duplicate events sent in
//! parallel must leave exactly the balance a serial run would.

use serde_json::json;
use z_billing_core::{TransactionType, UserId};
use z_billing_store::Store;

use crate::common::{TestHarness, TEST_SERVICE_KEY};

/// `n` copies of a service `POST {path}` with `body`, sent in parallel;
/// returns their statuses.
async fn parallel_posts(base_url: &str, path: &str, bodies: Vec<serde_json::Value>) -> Vec<u16> {
    let client = reqwest::Client::new();
    let calls: Vec<_> = bodies
        .into_iter()
        .map(|body| {
            let request = client
                .post(format!("{base_url}{path}"))
                .header("x-api-key", TEST_SERVICE_KEY)
                .header("x-service-name", "aura-gateway")
                .json(&body);
            tokio::spawn(async move { request.send().await.unwrap().status().as_u16() })
        })
        .collect();
    let mut statuses = Vec::new();
    for call in calls {
        statuses.push(call.await.unwrap());
    }
    statuses
}

/// Give `user_id` its signup grant through the API.
async fn signed_up(harness: &TestHarness, user_id: &UserId) {
    harness
        .server
        .post("/v1/credits/signup-grant")
        .add_header("x-api-key", TEST_SERVICE_KEY)
        .json(&json!({ "user_id": user_id.to_string() }))
        .await
        .assert_status_ok();
}

/// How many ledger rows of `kind` the user has.
async fn count(harness: &TestHarness, user_id: &UserId, kind: TransactionType) -> usize {
    let rows = harness
        .store
        .list_transactions_by_user(user_id, 1000, 0)
        .await
        .unwrap();
    rows.iter().filter(|tx| tx.transaction_type == kind).count()
}

fn check_body(user_id: &UserId) -> serde_json::Value {
    json!({ "user_id": user_id.to_string(), "required_cents": 1 })
}

fn usage_body(user_id: &UserId, event_id: &str, cost_cents: i64) -> serde_json::Value {
    json!({
        "event_id": event_id,
        "user_id": user_id.to_string(),
        "cost_cents": cost_cents,
        "metric": { "type": "llm_tokens", "provider": "anthropic", "model": "claude-sonnet-4-6",
                    "input_tokens": 10, "output_tokens": 10 },
    })
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn parallel_balance_checks_grant_each_lazy_grant_once() {
    let harness = TestHarness::new();
    let user_id = UserId::generate();
    signed_up(&harness, &user_id).await;
    let base_url = harness.serve_http().await;
    let bodies = (0..20).map(|_| check_body(&user_id)).collect();
    let statuses = parallel_posts(&base_url, "/v1/usage/check", bodies).await;
    assert!(statuses.iter().all(|s| *s == 200), "{statuses:?}");

    assert_eq!(
        count(&harness, &user_id, TransactionType::SignupGrant).await,
        1
    );
    assert_eq!(
        count(&harness, &user_id, TransactionType::MonthlyAllowance).await,
        1
    );
    assert_eq!(
        count(&harness, &user_id, TransactionType::DailyGrant).await,
        1
    );
    let account = harness.store_account(&user_id).await;
    assert_eq!(account.balance_cents, 5000 + 2500 + 50);
    assert_eq!(account.lifetime_granted_cents, 5000 + 2500 + 50);
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn grants_racing_debits_lose_no_debit() {
    let harness = TestHarness::new();
    let user_id = UserId::generate();
    signed_up(&harness, &user_id).await;
    let base_url = harness.serve_http().await;
    let usage = (0..20)
        .map(|i| usage_body(&user_id, &format!("evt-race-{i}"), 10))
        .collect();
    let checks = (0..20).map(|_| check_body(&user_id)).collect();
    let (debits, grants) = tokio::join!(
        parallel_posts(&base_url, "/v1/usage", usage),
        parallel_posts(&base_url, "/v1/usage/check", checks),
    );
    assert!(debits.iter().chain(&grants).all(|s| *s == 200));

    let account = harness.store_account(&user_id).await;
    assert_eq!(account.lifetime_used_cents, 200);
    assert_eq!(account.balance_cents, 5000 + 2500 + 50 - 200);
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_duplicate_usage_event_sent_in_parallel_debits_once() {
    let harness = TestHarness::new();
    let user_id = UserId::generate();
    signed_up(&harness, &user_id).await;
    let base_url = harness.serve_http().await;
    let bodies = (0..20)
        .map(|_| usage_body(&user_id, "evt-dup", 25))
        .collect();
    let statuses = parallel_posts(&base_url, "/v1/usage", bodies).await;
    assert_eq!(
        statuses.iter().filter(|s| **s == 200).count(),
        1,
        "{statuses:?}"
    );
    assert_eq!(
        statuses.iter().filter(|s| **s == 409).count(),
        19,
        "{statuses:?}"
    );
    assert_eq!(
        harness.store_account(&user_id).await.lifetime_used_cents,
        25
    );
}
