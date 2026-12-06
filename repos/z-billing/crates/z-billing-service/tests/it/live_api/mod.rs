//! Live API tests, against a running z-billing service (`#[ignore]`d).
//!
//! - `Z_BILLING_URL`: the service (default `http://localhost:8081`).
//! - `Z_BILLING_TEST_COOKIE_SECRET`: the service's `AUTH_COOKIE_SECRET`;
//!   user tokens are signed with it.
//! - `Z_BILLING_SERVICE_KEY` and `Z_BILLING_ADMIN_KEY`: its service and
//!   admin keys (default `test-service-key` and `test-admin-key`).
//!
//! Run with: `cargo test --test it live_api:: -- --nocapture --ignored`

use reqwest::Client;
use serde_json::{json, Value};
use z_billing_core::UserId;

use crate::common::sign_token;

mod batch_and_e2e;

fn env_or(name: &str, default: &str) -> String {
    std::env::var(name).unwrap_or_else(|_| default.to_string())
}

/// A test user on the live service.
struct Live {
    client: Client,
    base_url: String,
    user_id: UserId,
    auth: String,
    service_key: String,
    admin_key: String,
}

impl Live {
    fn new() -> Self {
        let user_id = UserId::generate();
        let secret = env_or(
            "Z_BILLING_TEST_COOKIE_SECRET",
            crate::common::TEST_COOKIE_SECRET,
        );
        Self {
            client: Client::new(),
            base_url: env_or("Z_BILLING_URL", "http://localhost:8081"),
            auth: format!("Bearer {}", sign_token(&user_id, &secret)),
            user_id,
            service_key: env_or("Z_BILLING_SERVICE_KEY", "test-service-key"),
            admin_key: env_or("Z_BILLING_ADMIN_KEY", "test-admin-key"),
        }
    }

    /// Send `request`, assert success and return the JSON body.
    async fn ok(request: reqwest::RequestBuilder) -> Value {
        let response = request.send().await.expect("request failed");
        let status = response.status();
        let text = response.text().await.unwrap();
        assert!(status.is_success(), "{status}: {text}");
        serde_json::from_str(&text).unwrap_or(Value::Null)
    }

    async fn user_get(&self, path: &str) -> Value {
        let url = format!("{}{path}", self.base_url);
        Self::ok(self.client.get(url).header("authorization", &self.auth)).await
    }

    async fn user_post(&self, path: &str, body: &Value) -> Value {
        let url = format!("{}{path}", self.base_url);
        Self::ok(
            self.client
                .post(url)
                .header("authorization", &self.auth)
                .json(body),
        )
        .await
    }

    async fn service_post(&self, path: &str, body: &Value) -> Value {
        let url = format!("{}{path}", self.base_url);
        let request = self
            .client
            .post(url)
            .header("x-api-key", &self.service_key)
            .header("x-service-name", "live-test");
        Self::ok(request.json(body)).await
    }

    /// Create the account and add `cents` through the admin endpoint.
    async fn funded_account(&self, cents: i64) {
        self.user_post("/v1/accounts", &json!({})).await;
        let url = format!("{}/v1/credits/add", self.base_url);
        let body = json!({ "user_id": self.user_id.to_string(), "amount_cents": cents, "reason": "Live test" });
        Self::ok(
            self.client
                .post(url)
                .header("x-admin-key", &self.admin_key)
                .json(&body),
        )
        .await;
    }

    fn usage(&self, metric: &Value) -> Value {
        json!({ "event_id": format!("live-{}", uuid::Uuid::new_v4()), "user_id": self.user_id.to_string(), "metric": metric })
    }
}

#[tokio::test]
#[ignore = "needs a running z-billing service at Z_BILLING_URL"]
async fn live_health_check() {
    let live = Live::new();
    let body = Live::ok(live.client.get(format!("{}/health", live.base_url))).await;
    assert_eq!(body["status"], "ok");
    assert_eq!(body["service"], "z-billing");
}

#[tokio::test]
#[ignore = "needs a running z-billing service at Z_BILLING_URL"]
async fn live_create_and_get_account() {
    let live = Live::new();
    live.user_post("/v1/accounts", &json!({})).await;
    let account = live.user_get("/v1/accounts/me").await;
    assert_eq!(account["user_id"], live.user_id.to_string());
}

#[tokio::test]
#[ignore = "needs a running z-billing service at Z_BILLING_URL"]
async fn live_credits_flow() {
    let live = Live::new();
    live.funded_account(10_000).await;
    let balance = live.user_get("/v1/credits/balance").await;
    assert!(balance["balance_cents"].as_i64().unwrap() >= 10_000);
    let transactions = live.user_get("/v1/credits/transactions").await;
    assert_ne!(
        transactions["transactions"].as_array().map_or(0, Vec::len),
        0
    );
}

#[tokio::test]
#[ignore = "needs a running z-billing service at Z_BILLING_URL"]
async fn live_usage_flow() {
    let live = Live::new();
    live.funded_account(50_000).await;
    let body = json!({ "user_id": live.user_id.to_string(), "required_cents": 1000 });
    let check = live.service_post("/v1/usage/check", &body).await;
    assert_eq!(check["sufficient"], true);
    let llm = json!({ "type": "llm_tokens", "provider": "anthropic", "model": "claude-3-5-sonnet",
                      "input_tokens": 5000, "output_tokens": 2000 });
    let charged = live.service_post("/v1/usage", &live.usage(&llm)).await;
    println!("LLM usage: {charged}");
    let compute = json!({ "type": "compute", "cpu_hours": 2.5, "memory_gb_hours": 5.0 });
    let charged = live.service_post("/v1/usage", &live.usage(&compute)).await;
    println!("Compute usage: {charged}");
    let balance = live.user_get("/v1/credits/balance").await;
    assert!(balance["balance_cents"].as_i64().unwrap() < 50_000);
}
