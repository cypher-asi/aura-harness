//! Webhooks: signatures, replays, and that a delivery credits once
//! however often (and however concurrently) it arrives.

use serde_json::json;
use z_billing_core::UserId;
use z_billing_service::crypto::{hmac_sha256_base64, hmac_sha256_hex};
use z_billing_service::stripe::client::SIGNATURE_TOLERANCE_SECS;
use z_billing_service::ServiceConfig;
use z_billing_store::Store;

use crate::common::{test_config, TestHarness};

const STRIPE_SECRET: &str = "whsec_test";
const LAGO_SECRET: &str = "lago_test";

fn webhook_harness() -> TestHarness {
    TestHarness::with_config(ServiceConfig {
        // Never called: these tests only receive webhooks.
        stripe_api_key: Some("sk_test_unused".into()),
        stripe_webhook_secret: Some(STRIPE_SECRET.into()),
        lago_webhook_secret: Some(LAGO_SECRET.into()),
        ..test_config()
    })
}

/// A paid credit checkout of `cents` for `user_id`.
fn checkout_event(event_id: &str, user_id: &UserId, cents: i64) -> String {
    json!({
        "id": event_id,
        "type": "checkout.session.completed",
        "data": { "object": {
            "id": format!("cs_{event_id}"),
            "mode": "payment",
            "payment_status": "paid",
            "client_reference_id": user_id.to_string(),
            "amount_total": cents,
            "metadata": { "credits_amount": cents.to_string() },
        }},
    })
    .to_string()
}

/// A `Stripe-Signature` header for `body` signed at `t`.
fn stripe_signature(body: &str, t: i64) -> String {
    let sig = hmac_sha256_hex(STRIPE_SECRET, &format!("{t}.{body}")).unwrap();
    format!("t={t},v1={sig}")
}

/// Deliver `body` to the Stripe webhook; returns the status.
async fn deliver_stripe(server: &axum_test::TestServer, body: &str, signature: &str) -> u16 {
    server
        .post("/webhooks/stripe")
        .add_header("stripe-signature", signature.to_string())
        .text(body.to_string())
        .await
        .status_code()
        .as_u16()
}

#[tokio::test]
async fn a_redelivered_checkout_credits_once() {
    let harness = webhook_harness();
    let user_id = UserId::generate();
    let body = checkout_event("evt_once", &user_id, 2500);
    let signature = stripe_signature(&body, chrono::Utc::now().timestamp());
    assert_eq!(
        deliver_stripe(&harness.server, &body, &signature).await,
        200
    );
    assert_eq!(
        deliver_stripe(&harness.server, &body, &signature).await,
        200
    );
    // The account didn't exist: it is created, as the money was taken.
    assert_eq!(harness.balance(&user_id).await, 2500);
    let account = harness.store_account(&user_id).await;
    assert_eq!(account.lifetime_purchased_cents, 2500);
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn concurrent_deliveries_of_one_checkout_credit_once() {
    let harness = webhook_harness();
    let user_id = UserId::generate();
    let body = checkout_event("evt_race", &user_id, 1000);
    let signature = stripe_signature(&body, chrono::Utc::now().timestamp());
    let base_url = harness.serve_http().await;
    let client = reqwest::Client::new();
    let deliveries: Vec<_> = (0..10)
        .map(|_| {
            let request = client
                .post(format!("{base_url}/webhooks/stripe"))
                .header("stripe-signature", signature.clone())
                .body(body.clone());
            tokio::spawn(async move { request.send().await.unwrap().status().as_u16() })
        })
        .collect();
    for delivery in deliveries {
        assert_eq!(delivery.await.unwrap(), 200);
    }
    let account = harness.store.get_account(&user_id).await.unwrap().unwrap();
    assert_eq!(account.balance_cents, 1000);
    assert_eq!(account.lifetime_purchased_cents, 1000);
}

#[tokio::test]
async fn stale_and_forged_stripe_deliveries_are_refused() {
    let harness = webhook_harness();
    let user_id = UserId::generate();
    let body = checkout_event("evt_stale", &user_id, 500);
    let old = chrono::Utc::now().timestamp() - SIGNATURE_TOLERANCE_SECS - 60;
    assert_eq!(
        deliver_stripe(&harness.server, &body, &stripe_signature(&body, old)).await,
        400
    );

    let now = chrono::Utc::now().timestamp();
    let forged = format!("t={now},v1={}", "0".repeat(64));
    assert_eq!(deliver_stripe(&harness.server, &body, &forged).await, 400);
    let tampered = checkout_event("evt_stale", &user_id, 50_000);
    let signature = stripe_signature(&body, now);
    assert_eq!(
        deliver_stripe(&harness.server, &tampered, &signature).await,
        400
    );
    let unsigned = harness
        .server
        .post("/webhooks/stripe")
        .text(body.clone())
        .await;
    unsigned.assert_status_bad_request();
    assert!(harness.store_has_no_account(&user_id).await);
}

/// A Lago `subscription.started` for `user_id` on the Pro plan.
fn lago_started(user_id: &UserId, lago_id: &str) -> String {
    json!({
        "webhook_type": "subscription.started",
        "object_type": "subscription",
        "subscription": {
            "lago_id": lago_id,
            "external_customer_id": user_id.to_string(),
            "plan_code": "pro",
        },
    })
    .to_string()
}

async fn deliver_lago(harness: &TestHarness, body: &str, signature: &str) -> u16 {
    harness
        .server
        .post("/webhooks/lago")
        .add_header("x-lago-signature", signature.to_string())
        .text(body.to_string())
        .await
        .status_code()
        .as_u16()
}

#[tokio::test]
async fn lago_accepts_base64_and_hex_signatures_and_credits_once() {
    let harness = webhook_harness();
    let user_id = UserId::generate();
    let body = lago_started(&user_id, "sub_1");
    let base64 = hmac_sha256_base64(LAGO_SECRET, &body).unwrap();
    let hex = hmac_sha256_hex(LAGO_SECRET, &body).unwrap();
    assert_eq!(deliver_lago(&harness, &body, &base64).await, 200);
    assert_eq!(deliver_lago(&harness, &body, &hex).await, 200);
    assert_eq!(
        harness.balance(&user_id).await,
        z_billing_core::PRO_PLAN_CREDITS
    );
    assert_eq!(deliver_lago(&harness, &body, "bad-signature").await, 400);
}
