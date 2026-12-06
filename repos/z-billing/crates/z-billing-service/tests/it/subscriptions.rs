//! Subscription status integration tests: `GET /v1/subscriptions/me`.

use crate::common::TestHarness;
use chrono::{Duration, TimeZone, Utc};
use z_billing_core::{Account, Plan, Subscription, SubscriptionStatus};
use z_billing_store::Store;

#[tokio::test]
async fn status_without_a_subscription_is_the_free_plan_with_no_period() {
    let harness = TestHarness::new();
    harness
        .store
        .put_account(&Account::new(harness.test_user_id))
        .await
        .expect("account stored");

    let response = harness
        .server
        .get("/v1/subscriptions/me")
        .add_header("authorization", harness.user_auth_header())
        .await;

    response.assert_status_ok();
    let body: serde_json::Value = response.json();
    assert_eq!(body["plan"], "mortal");
    assert_eq!(body["is_subscribed"], false);
    assert_eq!(body["monthly_price_cents"], 0);
    assert!(body["monthly_credits"].as_i64().unwrap_or(0) > 0);
    assert!(body.get("status").is_none());
    assert!(body.get("current_period_start").is_none());
    assert!(body.get("current_period_end").is_none());
}

#[tokio::test]
async fn status_with_a_subscription_reports_its_status_period_and_price() {
    let harness = TestHarness::new();
    let start = Utc
        .with_ymd_and_hms(2025, 6, 1, 0, 0, 0)
        .single()
        .expect("a valid date");
    let mut account = Account::new(harness.test_user_id);
    account.subscription = Some(Subscription {
        plan: Plan::Pro,
        status: SubscriptionStatus::Cancelled,
        current_period_start: start,
        current_period_end: start + Duration::days(30),
        lago_subscription_id: String::new(),
        stripe_subscription_id: Some("sub_test".into()),
        created_at: start,
    });
    harness
        .store
        .put_account(&account)
        .await
        .expect("account stored");

    let response = harness
        .server
        .get("/v1/subscriptions/me")
        .add_header("authorization", harness.user_auth_header())
        .await;

    response.assert_status_ok();
    let body: serde_json::Value = response.json();
    assert_eq!(body["plan"], "pro");
    assert_eq!(body["is_subscribed"], false);
    assert_eq!(body["status"], "cancelled");
    assert_eq!(body["monthly_price_cents"], Plan::Pro.monthly_price_cents());
    assert_eq!(body["monthly_credits"], Plan::Pro.monthly_credits());
    assert_eq!(body["current_period_start"], start.to_rfc3339());
    assert_eq!(
        body["current_period_end"],
        (start + Duration::days(30)).to_rfc3339()
    );
}
