//! Concurrent settings edits over real HTTP, on `MemoryStore` and on a
//! real Postgres (skipped without one): a user's auto-refill change, a
//! Stripe subscription webhook and a signup's ZERO Pro flag arrive at
//! once, and every account must keep all three. Before `edit_account`,
//! each handler wrote back the whole profile it had read, undoing the
//! others' fields.

use std::sync::Arc;

use serde_json::json;
use z_billing_core::{Account, SubscriptionStatus, UserId};
use z_billing_service::crypto::hmac_sha256_hex;
use z_billing_service::{create_router, AppState, ServiceConfig};
use z_billing_store::{MemoryStore, Store};

use crate::common::{bearer, test_config, TEST_SERVICE_KEY};

const STRIPE_SECRET: &str = "whsec_settings";
const USERS: usize = 20;

/// Serve the app on `store` over real HTTP; returns its base URL.
async fn serve(store: Arc<dyn Store>) -> String {
    let config = ServiceConfig {
        // Never called: the webhook only updates the account.
        stripe_api_key: Some("sk_test_unused".into()),
        stripe_webhook_secret: Some(STRIPE_SECRET.into()),
        ..test_config()
    };
    let router = create_router(AppState::new(store, config));
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    tokio::spawn(async move { axum::serve(listener, router).await });
    format!("http://{addr}")
}

/// A signed `customer.subscription.updated` for `user_id`.
fn subscription_webhook(
    client: &reqwest::Client,
    base: &str,
    user_id: &UserId,
) -> reqwest::RequestBuilder {
    let body = json!({
        "id": format!("evt_{user_id}"),
        "type": "customer.subscription.updated",
        "data": { "object": {
            "id": format!("sub_{user_id}"),
            "customer": format!("cus_{user_id}"),
            "status": "active",
            "metadata": { "user_id": user_id.to_string() },
        }},
    })
    .to_string();
    let t = chrono::Utc::now().timestamp();
    let sig = hmac_sha256_hex(STRIPE_SECRET, &format!("{t}.{body}")).unwrap();
    client
        .post(format!("{base}/webhooks/stripe"))
        .header("stripe-signature", format!("t={t},v1={sig}"))
        .body(body)
}

/// The three settings writes for `user_id`, as requests.
fn three_edits(
    client: &reqwest::Client,
    base: &str,
    user_id: &UserId,
) -> [reqwest::RequestBuilder; 3] {
    let auto_refill = client
        .post(format!("{base}/v1/credits/auto-refill"))
        .header("authorization", bearer(user_id))
        .json(&json!({ "enabled": true, "trigger_below_cents": 700, "refill_amount_cents": 3000 }));
    let signup = client
        .post(format!("{base}/v1/credits/signup-grant"))
        .header("x-api-key", TEST_SERVICE_KEY)
        .json(&json!({ "user_id": user_id.to_string(), "is_zero_pro": true }));
    [
        auto_refill,
        subscription_webhook(client, base, user_id),
        signup,
    ]
}

/// Every user's three edits at once; each account must keep all three.
async fn concurrent_settings_edits_all_land(store: Arc<dyn Store>) {
    let base = serve(Arc::clone(&store)).await;
    let mut users = Vec::with_capacity(USERS);
    for _ in 0..USERS {
        let user_id = UserId::generate();
        assert!(store.create_account(&Account::new(user_id)).await.unwrap());
        users.push(user_id);
    }
    let client = reqwest::Client::new();
    let calls: Vec<_> = users
        .iter()
        .flat_map(|user_id| three_edits(&client, &base, user_id))
        .map(|request| tokio::spawn(async move { request.send().await.unwrap().status() }))
        .collect();
    for call in calls {
        assert!(call.await.unwrap().is_success());
    }
    for user_id in &users {
        let account = store.get_account(user_id).await.unwrap().unwrap();
        let refill = account.auto_refill.as_ref().expect("auto-refill kept");
        assert_eq!(refill.trigger_below_cents, 700, "{user_id}");
        let subscription = account.subscription.as_ref().expect("subscription kept");
        assert_eq!(subscription.status, SubscriptionStatus::Active);
        assert_eq!(account.stripe_customer_id, Some(format!("cus_{user_id}")));
        assert!(account.is_zero_pro, "ZERO Pro flag kept for {user_id}");
        assert_eq!(account.balance_cents, 5000, "the signup grant, once");
    }
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn memory_concurrent_settings_edits_all_land() {
    concurrent_settings_edits_all_land(Arc::new(MemoryStore::new())).await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn postgres_concurrent_settings_edits_all_land() {
    let Some(db) = z_billing_store::testing::TestDb::create().await.unwrap() else {
        return;
    };
    concurrent_settings_edits_all_land(db.store()).await;
    db.drop_schema().await.unwrap();
}
