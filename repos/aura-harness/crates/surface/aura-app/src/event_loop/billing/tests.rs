//! Profile › Billing's session side: z-billing's JSON mapped to the page's
//! snapshot, and the loads against a stub gateway on `127.0.0.1:0`.

use super::client::Gateway;
use super::map::{credit_kind, subscription_state, time_ms, usage};
use super::wire::SubscriptionWire;
use aura_ui::events::{
    BillingUpdate, CreditKind, CreditTransactionView, PaymentsView, SubscriptionState,
    SubscriptionView, UsageWindow,
};
use axum::http::{HeaderMap, StatusCode};
use axum::routing::get;
use axum::{Json, Router};
use serde_json::{json, Value};
use tokio::net::TcpListener;

/// 2025-06-15 00:00 UTC.
const JUNE_15: i64 = 1_749_945_600_000;
const DAY: i64 = 86_400_000;

#[test]
fn transaction_types_map_to_kinds_and_unknown_ones_keep_their_name() {
    let table = [
        ("purchase", CreditKind::Purchase),
        ("usage", CreditKind::Usage),
        ("subscriptiongrant", CreditKind::SubscriptionGrant),
        ("subscription_grant", CreditKind::SubscriptionGrant),
        ("monthlyallowance", CreditKind::MonthlyAllowance),
        ("refund", CreditKind::Refund),
        ("bonus", CreditKind::Bonus),
        ("autorefill", CreditKind::AutoRefill),
        ("signupgrant", CreditKind::SignupGrant),
        ("dailygrant", CreditKind::DailyGrant),
        ("ReferralBonus", CreditKind::ReferralBonus),
        ("cashback", CreditKind::Other("cashback".into())),
    ];
    for (name, kind) in table {
        assert_eq!(credit_kind(name), kind, "{name}");
    }
}

#[test]
fn subscription_states_follow_status_then_is_subscribed() {
    let table = [
        (Some("active"), false, Some(SubscriptionState::Active)),
        (Some("cancelled"), false, Some(SubscriptionState::Cancelled)),
        (Some("past_due"), true, Some(SubscriptionState::PastDue)),
        (
            Some("paused"),
            true,
            Some(SubscriptionState::Other("paused".into())),
        ),
        // An older z-billing sends no status.
        (None, true, Some(SubscriptionState::Active)),
        (None, false, None),
    ];
    for (status, subscribed, want) in table {
        assert_eq!(subscription_state(status, subscribed), want, "{status:?}");
    }
}

#[test]
fn times_read_as_rfc3339_and_nothing_else() {
    assert_eq!(time_ms("2025-06-15T00:00:00+00:00"), Some(JUNE_15));
    assert_eq!(time_ms("2025-06-15T02:00:00+02:00"), Some(JUNE_15));
    assert_eq!(time_ms("yesterday"), None);
    assert_eq!(time_ms(""), None);
}

fn spent(day: i64, kind: CreditKind, amount: i64) -> CreditTransactionView {
    CreditTransactionView {
        id: format!("tx-{day}"),
        kind,
        amount_cents: amount,
        balance_after_cents: 0,
        description: String::new(),
        at_ms: Some(JUNE_15 + day * DAY),
    }
}

fn subscribed_from(day: i64) -> SubscriptionView {
    SubscriptionView {
        plan: "pro".into(),
        state: Some(SubscriptionState::Active),
        period_start_ms: Some(JUNE_15 + day * DAY),
        ..SubscriptionView::default()
    }
}

#[test]
fn usage_sums_the_periods_usage_only() {
    // Newest first, as z-billing lists them.
    let history = [
        spent(9, CreditKind::Usage, -40),
        spent(8, CreditKind::Purchase, 500),
        spent(6, CreditKind::Usage, -60),
        spent(4, CreditKind::Usage, -1000),
    ];
    let usage = usage(&subscribed_from(5), &history, true, JUNE_15 + 10 * DAY)
        .expect("the history reaches back past the period's start");
    assert_eq!(usage.used_cents, 100);
    assert_eq!(usage.window, UsageWindow::Period);
    assert_eq!(usage.since_ms, JUNE_15 + 5 * DAY);
}

#[test]
fn usage_is_unknown_when_more_history_may_be_in_the_period() {
    let history = [spent(9, CreditKind::Usage, -40)];
    assert_eq!(
        usage(&subscribed_from(5), &history, true, JUNE_15 + 10 * DAY),
        None
    );
    // All of it loaded: the sum is whole.
    let whole = usage(&subscribed_from(5), &history, false, JUNE_15 + 10 * DAY);
    assert_eq!(whole.map(|u| u.used_cents), Some(40));
}

#[test]
fn the_free_plan_counts_the_last_30_days() {
    let free = SubscriptionView {
        plan: "mortal".into(),
        ..SubscriptionView::default()
    };
    let now = JUNE_15 + 40 * DAY;
    let history = [
        spent(39, CreditKind::Usage, -7),
        spent(5, CreditKind::Usage, -900),
    ];
    let usage = usage(&free, &history, false, now).expect("everything is loaded");
    assert_eq!(usage.window, UsageWindow::Last30Days);
    assert_eq!(usage.used_cents, 7);
}

#[test]
fn a_subscription_without_new_fields_still_reads() {
    let wire: SubscriptionWire = serde_json::from_value(json!({
        "plan": "pro",
        "is_subscribed": true,
        "monthly_credits": 5000,
        "current_period_end": "2025-07-15T00:00:00Z",
    }))
    .expect("the older shape reads");
    assert_eq!(wire.monthly_price_cents, None);
    assert_eq!(wire.status, None);
}

// ---------------------------------------------------------------------------
// Loads against a stub gateway
// ---------------------------------------------------------------------------

/// What the stub answers on one route.
type Answer = (StatusCode, Value);

fn ok(body: Value) -> Answer {
    (StatusCode::OK, body)
}

fn account() -> Answer {
    ok(json!({
        "user_id": "u1",
        "balance_cents": 123_456,
        "balance_formatted": "$1234.56",
        "lifetime_purchased_cents": 100_000,
        "lifetime_granted_cents": 30_000,
        "lifetime_used_cents": 6_544,
        "plan": "pro",
        "auto_refill_enabled": true,
        "created_at": "2025-01-01T00:00:00Z",
    }))
}

fn subscription() -> Answer {
    ok(json!({
        "plan": "pro",
        "is_subscribed": true,
        "monthly_credits": 5000,
        "monthly_price_cents": 2000,
        "status": "active",
        "current_period_start": "2025-06-15T00:00:00Z",
        "current_period_end": "2025-07-15T00:00:00Z",
    }))
}

fn transactions() -> Answer {
    ok(json!({
        "transactions": [
            {"id": "t2", "amount_cents": -250, "transaction_type": "usage",
             "balance_after_cents": 123_456, "description": "claude-sonnet",
             "created_at": "2025-06-20T10:00:00Z"},
            {"id": "t1", "amount_cents": 5000, "transaction_type": "subscriptiongrant",
             "balance_after_cents": 123_706, "description": "Pro monthly credits",
             "created_at": "2025-06-15T00:00:00Z"},
        ],
        "has_more": false,
    }))
}

fn payments() -> Answer {
    ok(json!({
        "payments": [{"id": "pi_1", "amount_cents": 2000, "amount_formatted": "$20.00",
                      "currency": "USD", "status": "succeeded", "description": null,
                      "created_at": "2025-06-15T00:00:05Z"}],
        "has_more": false,
    }))
}

/// A gateway answering the four billing routes with `answers` (account,
/// subscription, transactions, payments), each checking the token.
async fn stub(answers: [Answer; 4]) -> String {
    let [a, s, t, p] = answers;
    let route = |answer: Answer| {
        get(move |headers: HeaderMap| async move {
            let signed_in = headers
                .get("authorization")
                .is_some_and(|v| v.as_bytes() == b"Bearer good-token");
            if signed_in {
                (answer.0, Json(answer.1))
            } else {
                (
                    StatusCode::UNAUTHORIZED,
                    Json(json!({"error": {"code": "UNAUTHORIZED"}})),
                )
            }
        })
    };
    let app = Router::new()
        .route("/v1/billing/account", route(a))
        .route("/v1/billing/subscription", route(s))
        .route("/v1/billing/transactions", route(t))
        .route("/v1/billing/payments", route(p));
    let listener = TcpListener::bind("127.0.0.1:0").await.expect("a port");
    let url = format!("http://{}", listener.local_addr().expect("its address"));
    tokio::spawn(async move { axum::serve(listener, app).await.ok() });
    url
}

async fn load(base: &str, token: &str) -> BillingUpdate {
    Gateway::new(base, token.to_string())
        .expect("a client")
        .load(JUNE_15 + 10 * DAY)
        .await
}

#[tokio::test]
async fn a_full_load_maps_every_part() {
    let base = stub([account(), subscription(), transactions(), payments()]).await;
    let BillingUpdate::Loaded(snapshot) = load(&base, "good-token").await else {
        panic!("loaded");
    };
    assert_eq!(snapshot.credits.balance_cents, 123_456);
    assert!(snapshot.credits.auto_refill);
    assert_eq!(snapshot.subscription.plan, "pro");
    assert_eq!(snapshot.subscription.monthly_price_cents, Some(2000));
    assert_eq!(snapshot.subscription.period_start_ms, Some(JUNE_15));
    assert_eq!(snapshot.transactions.len(), 2);
    assert_eq!(snapshot.transactions[1].kind, CreditKind::SubscriptionGrant);
    assert_eq!(snapshot.usage.map(|u| u.used_cents), Some(250));
    let PaymentsView::Listed { payments, more } = &snapshot.payments else {
        panic!("payments listed");
    };
    assert!(!more);
    assert_eq!(payments[0].currency, "usd");
    assert_eq!(payments[0].description, None);
}

#[tokio::test]
async fn no_token_is_signed_out_without_a_read() {
    let update = super::load("http://127.0.0.1:9", None).await;
    assert_eq!(update, BillingUpdate::SignedOut);
}

#[tokio::test]
async fn a_refused_token_says_sign_in_again() {
    let base = stub([account(), subscription(), transactions(), payments()]).await;
    let BillingUpdate::Failed { message } = load(&base, "stale-token").await else {
        panic!("failed");
    };
    assert!(message.contains("Sign out and in again"), "{message}");
}

#[tokio::test]
async fn a_gateway_without_the_routes_says_so() {
    let app = Router::new();
    let listener = TcpListener::bind("127.0.0.1:0").await.expect("a port");
    let base = format!("http://{}", listener.local_addr().expect("its address"));
    tokio::spawn(async move { axum::serve(listener, app).await.ok() });
    let BillingUpdate::Failed { message } = load(&base, "good-token").await else {
        panic!("failed");
    };
    assert!(message.contains("does not serve billing yet"), "{message}");
}

#[tokio::test]
async fn an_unreachable_gateway_is_unavailable() {
    let listener = TcpListener::bind("127.0.0.1:0").await.expect("a port");
    let base = format!("http://{}", listener.local_addr().expect("its address"));
    drop(listener);
    let BillingUpdate::Failed { message } = load(&base, "good-token").await else {
        panic!("failed");
    };
    assert_eq!(message, "Billing is unavailable right now.");
}

#[tokio::test]
async fn payments_fail_on_their_own_and_no_customer_is_none() {
    let stripe_down = (
        StatusCode::SERVICE_UNAVAILABLE,
        json!({"error": {"code": "BILLING_UNAVAILABLE", "message": "down"}}),
    );
    let base = stub([account(), subscription(), transactions(), stripe_down]).await;
    let BillingUpdate::Loaded(snapshot) = load(&base, "good-token").await else {
        panic!("loaded");
    };
    assert!(matches!(snapshot.payments, PaymentsView::Unavailable(_)));

    let no_customer = (
        StatusCode::NOT_FOUND,
        json!({"error": {"code": "not_found", "message": "No Stripe customer linked to account"}}),
    );
    let base = stub([account(), subscription(), transactions(), no_customer]).await;
    let BillingUpdate::Loaded(snapshot) = load(&base, "good-token").await else {
        panic!("loaded");
    };
    assert_eq!(
        snapshot.payments,
        PaymentsView::Listed {
            payments: Vec::new(),
            more: false
        }
    );
}

#[test]
fn invalid_gateway_configuration_fails_before_forwarding_a_token() {
    for url in [
        "http://router.example",
        "https://someone:private@router.example",
        "https://router.example?auth=private",
        "not a url",
    ] {
        let error = Gateway::new(url, "fixture".into())
            .err()
            .expect("configuration error");
        assert!(error.contains("HTTPS gateway"));
        assert!(!error.contains("private"));
    }
}

#[tokio::test]
async fn missing_payment_configuration_is_not_an_empty_payment_history() {
    let missing = (
        StatusCode::SERVICE_UNAVAILABLE,
        json!({"error":{"code":"PAYMENTS_NOT_CONFIGURED"}}),
    );
    let base = stub([account(), subscription(), transactions(), missing]).await;
    let BillingUpdate::Loaded(snapshot) = load(&base, "good-token").await else {
        panic!("expected partial page");
    };
    assert_eq!(
        snapshot.payments,
        PaymentsView::Unavailable("Hosted payments are not configured.".into())
    );
}
