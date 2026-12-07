//! Accounts, ledger rows and usage events for the conformance checks.

use std::sync::Arc;

use chrono::{DateTime, Duration, Utc};
use z_billing_core::{
    Account, AutoRefill, CreditTransaction, Plan, Subscription, SubscriptionStatus, UsageEvent,
    UsageMetric, UsageSource, UserId,
};
use z_billing_store::{CreditRequest, Store};

/// A whole second, so it survives Postgres's microsecond timestamps.
pub fn fixed_time() -> DateTime<Utc> {
    DateTime::from_timestamp(1_760_000_000, 0).unwrap()
}

/// A fresh account with every field set.
pub fn full_account() -> Account {
    let mut account = Account::new(UserId::generate());
    let t = fixed_time();
    account.balance_cents = 1234;
    account.lifetime_purchased_cents = 2000;
    account.lifetime_granted_cents = 300;
    account.lifetime_used_cents = 1066;
    account.subscription = Some(Subscription {
        plan: Plan::Crusader,
        status: SubscriptionStatus::Active,
        current_period_start: t,
        current_period_end: t + Duration::days(30),
        lago_subscription_id: String::new(),
        stripe_subscription_id: Some("sub_123".into()),
        created_at: t,
    });
    account.auto_refill = Some(AutoRefill {
        enabled: true,
        trigger_below_cents: 500,
        refill_amount_cents: 2500,
    });
    account.lago_customer_id = Some("lago_1".into());
    account.stripe_customer_id = Some(format!("cus_{}", account.user_id));
    account.is_zero_pro = true;
    account.referred_by = Some(UserId::generate().to_string());
    account.signup_grant_at = Some(t);
    account.last_daily_grant_at = Some(t + Duration::hours(1));
    account.last_monthly_grant_at = Some(t + Duration::hours(2));
    account.created_at = t;
    account.updated_at = t + Duration::hours(3);
    account
}

/// A new account with a zero balance, stored.
pub async fn new_account(store: &Arc<dyn Store>) -> UserId {
    let user_id = UserId::generate();
    assert!(store.create_account(&Account::new(user_id)).await.unwrap());
    user_id
}

/// A new account with `cents` purchased, stored.
pub async fn funded_account(store: &Arc<dyn Store>, cents: i64) -> UserId {
    let user_id = new_account(store).await;
    let tx = CreditTransaction::purchase(user_id, cents, 0, "funding".into());
    store.credit(&CreditRequest::always(tx)).await.unwrap();
    user_id
}

/// A usage event of `cost_cents` for `user_id`.
pub fn usage(user_id: UserId, event_id: &str, cost_cents: i64) -> (UsageEvent, CreditTransaction) {
    let event = UsageEvent {
        event_id: event_id.to_string(),
        user_id,
        agent_id: None,
        source: UsageSource::Custom("test".into()),
        metric: UsageMetric::ApiCalls {
            endpoint: "/x".into(),
        },
        quantity: 1.0,
        cost_cents,
        timestamp: fixed_time(),
        metadata: serde_json::json!({ "k": "v" }),
    };
    let tx = CreditTransaction::usage(
        user_id,
        cost_cents,
        0,
        "usage".into(),
        event.metadata.clone(),
    );
    (event, tx)
}

/// The JSON of a value, for comparing types without `PartialEq`.
pub fn json<T: serde::Serialize>(value: &T) -> serde_json::Value {
    serde_json::to_value(value).unwrap()
}
