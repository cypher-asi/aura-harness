//! Changing the subscription against a stub gateway on `127.0.0.1:0`:
//! the Stripe link opened (through a recording opener, never a real
//! browser), the watch ending `Done`, `NotYet` or `Failed`, a link that
//! is not plain `https` refused, and z-billing's refusal shown as it is.

use std::sync::{Arc, Mutex};
use std::time::Duration;

use super::actions::{act, is_safe_link, Acting, Watch};
use aura_ui::events::{ActionOutcome, BillingAction, BillingUpdate, PaidPlan};
use aura_ui::UiCommand;
use axum::http::StatusCode;
use axum::routing::{get, post};
use axum::{Json, Router};
use serde_json::{json, Value};
use tokio::net::TcpListener;
use tokio::sync::mpsc;

/// A watch that reads every millisecond for at most `ms`.
const fn quick(ms: u64) -> Watch {
    Watch {
        every: Duration::from_millis(1),
        for_at_most: Duration::from_millis(ms),
    }
}

/// An answer of the stub: a status and a JSON body.
type Answer = (StatusCode, Value);

/// What the stub gateway answers, and what it was sent.
struct Stub {
    /// Checkout's and the portal's answer
    link: Answer,
    /// Cancel's answer
    cancel: Answer,
    /// The subscription's answers in turn; the last one repeats
    subscriptions: Vec<Answer>,
    /// Checkout's bodies
    checkouts: Vec<Value>,
}

type Shared = Arc<Mutex<Stub>>;

fn ok(body: Value) -> Answer {
    (StatusCode::OK, body)
}

fn free() -> Answer {
    ok(json!({"plan": "mortal", "is_subscribed": false, "monthly_credits": 2500}))
}

fn subscribed(status: &str) -> Answer {
    ok(json!({"plan": "pro", "is_subscribed": status == "active",
        "monthly_credits": 5000, "status": status}))
}

fn stub_with(link: Answer, subscriptions: Vec<Answer>) -> Shared {
    Arc::new(Mutex::new(Stub {
        link,
        cancel: ok(json!({"cancelled": true})),
        subscriptions,
        checkouts: Vec::new(),
    }))
}

/// Serve `stub` as the gateway; its address.
async fn serve(stub: &Shared) -> String {
    let (a, b, c, d) = (stub.clone(), stub.clone(), stub.clone(), stub.clone());
    let reply = |(status, body): Answer| (status, Json(body));
    let app = Router::new()
        .route(
            "/v1/billing/subscription/checkout",
            post(move |Json(body): Json<Value>| async move {
                let mut stub = a.lock().unwrap();
                stub.checkouts.push(body);
                reply(stub.link.clone())
            }),
        )
        .route(
            "/v1/billing/subscription/portal",
            post(move || async move { reply(b.lock().unwrap().link.clone()) }),
        )
        .route(
            "/v1/billing/subscription/cancel",
            post(move || async move { reply(c.lock().unwrap().cancel.clone()) }),
        )
        .route(
            "/v1/billing/subscription",
            get(move || async move {
                let mut stub = d.lock().unwrap();
                let answer = if stub.subscriptions.len() > 1 {
                    stub.subscriptions.remove(0)
                } else {
                    stub.subscriptions[0].clone()
                };
                reply(answer)
            }),
        );
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let url = format!("http://{}", listener.local_addr().unwrap());
    tokio::spawn(async move { axum::serve(listener, app).await.ok() });
    url
}

/// The links opened, and an opener that records them and answers
/// `started`.
fn recording(started: bool) -> (Arc<Mutex<Vec<String>>>, Acting) {
    let opened: Arc<Mutex<Vec<String>>> = Arc::default();
    let seen = opened.clone();
    let acting = Acting {
        open: Arc::new(move |url: &str| {
            seen.lock().unwrap().push(url.to_string());
            started
        }),
        subscribe: quick(2_000),
        cancel: quick(2_000),
    };
    (opened, acting)
}

/// Run `action` to its end; every outcome it sent, in order.
async fn run(
    base: String,
    token: Option<&str>,
    action: BillingAction,
    acting: Acting,
) -> Vec<ActionOutcome> {
    let (tx, mut rx) = mpsc::channel(16);
    act(tx, 7, base, token.map(str::to_string), action, acting).await;
    let mut outcomes = Vec::new();
    while let Ok(command) = rx.try_recv() {
        match command {
            UiCommand::Billing(
                7,
                BillingUpdate::Action {
                    action: was,
                    outcome,
                },
            ) => {
                assert_eq!(was, action);
                outcomes.push(outcome);
            }
            other => panic!("not an action's answer: {other:?}"),
        }
    }
    outcomes
}

const CHECKOUT: &str = "https://checkout.stripe.com/c/pay/cs_test_1";

#[tokio::test]
async fn subscribing_opens_checkout_then_is_done_once_subscribed() {
    let stub = stub_with(
        ok(json!({ "url": CHECKOUT })),
        vec![free(), free(), subscribed("active")],
    );
    let base = serve(&stub).await;
    let (opened, acting) = recording(true);
    let action = BillingAction::Subscribe(PaidPlan::Crusader);
    let outcomes = run(base, Some("good-token"), action, acting).await;
    assert_eq!(outcomes, [ActionOutcome::Opened, ActionOutcome::Done]);
    assert_eq!(opened.lock().unwrap().as_slice(), [CHECKOUT]);
    assert_eq!(
        stub.lock().unwrap().checkouts,
        [json!({"plan": "crusader"})]
    );
}

#[tokio::test]
async fn subscribing_that_never_shows_is_not_yet() {
    let stub = stub_with(ok(json!({ "url": CHECKOUT })), vec![free()]);
    let base = serve(&stub).await;
    let (_, mut acting) = recording(true);
    acting.subscribe = quick(30);
    let action = BillingAction::Subscribe(PaidPlan::Pro);
    let outcomes = run(base, Some("good-token"), action, acting).await;
    assert_eq!(outcomes, [ActionOutcome::Opened, ActionOutcome::NotYet]);
}

#[tokio::test]
async fn failed_browser_launch_never_discloses_the_session_or_watches() {
    let stub = stub_with(ok(json!({"url": CHECKOUT})), vec![]);
    let (_, acting) = recording(false);
    let outcomes = run(
        serve(&stub).await,
        Some("token"),
        BillingAction::Subscribe(PaidPlan::Pro),
        acting,
    )
    .await;
    assert_eq!(
        outcomes,
        [ActionOutcome::Failed(
            "Stripe Checkout could not be opened: start a browser and try again.".into()
        )]
    );
}

#[tokio::test]
async fn a_link_for_the_wrong_action_is_never_opened() {
    let stub = stub_with(
        ok(json!({"url": "https://billing.stripe.com/p/session/private"})),
        vec![free()],
    );
    let base = serve(&stub).await;
    let (opened, acting) = recording(true);
    let action = BillingAction::Subscribe(PaidPlan::Pro);
    let outcomes = run(base, Some("good-token"), action, acting).await;
    let [ActionOutcome::Failed(why)] = outcomes.as_slice() else {
        panic!("failed: {outcomes:?}");
    };
    assert_eq!(
        why,
        "Stripe Checkout could not be opened: unexpected Stripe link."
    );
    assert!(opened.lock().unwrap().is_empty());
}

#[tokio::test]
async fn z_billings_refusal_is_shown_in_its_own_words() {
    let refusal = (
        StatusCode::BAD_REQUEST,
        json!({"error": {"code": "bad_request", "message": "You already have a subscription."}}),
    );
    let stub = stub_with(refusal, vec![free()]);
    let base = serve(&stub).await;
    let (opened, acting) = recording(true);
    let action = BillingAction::Subscribe(PaidPlan::Sage);
    let outcomes = run(base, Some("good-token"), action, acting).await;
    assert_eq!(
        outcomes,
        [ActionOutcome::Failed(
            "Stripe Checkout could not be opened: You already have a subscription.".into()
        )]
    );
    assert!(opened.lock().unwrap().is_empty());
}

#[tokio::test]
async fn managing_opens_the_portal_and_does_not_watch() {
    let portal = "https://billing.stripe.com/p/session/test_1";
    // A refused token would fail a watch: there is none.
    let stub = stub_with(
        ok(json!({ "url": portal })),
        vec![(StatusCode::UNAUTHORIZED, json!({}))],
    );
    let base = serve(&stub).await;
    let (opened, acting) = recording(true);
    let outcomes = run(base, Some("good-token"), BillingAction::Manage, acting).await;
    assert_eq!(outcomes, [ActionOutcome::Opened]);
    assert_eq!(opened.lock().unwrap().as_slice(), [portal]);
}

#[tokio::test]
async fn cancelling_is_done_once_the_status_reads_cancelled() {
    let stub = stub_with(
        ok(json!({ "url": CHECKOUT })),
        vec![subscribed("active"), subscribed("cancelled")],
    );
    let base = serve(&stub).await;
    let (opened, acting) = recording(true);
    let outcomes = run(base, Some("good-token"), BillingAction::Cancel, acting).await;
    assert_eq!(outcomes, [ActionOutcome::Done]);
    assert!(opened.lock().unwrap().is_empty());
}

#[tokio::test]
async fn a_cancel_that_never_shows_is_not_yet() {
    let stub = stub_with(ok(json!({ "url": CHECKOUT })), vec![subscribed("active")]);
    let base = serve(&stub).await;
    let (_, mut acting) = recording(true);
    acting.cancel = quick(30);
    let outcomes = run(base, Some("good-token"), BillingAction::Cancel, acting).await;
    assert_eq!(outcomes, [ActionOutcome::NotYet]);
}

#[tokio::test]
async fn a_refused_token_ends_the_watch() {
    let unauthorized = (
        StatusCode::UNAUTHORIZED,
        json!({"error": {"code": "UNAUTHORIZED"}}),
    );
    let stub = stub_with(ok(json!({ "url": CHECKOUT })), vec![unauthorized]);
    let base = serve(&stub).await;
    let (_, acting) = recording(true);
    let outcomes = run(base, Some("good-token"), BillingAction::Cancel, acting).await;
    let [ActionOutcome::Failed(why)] = outcomes.as_slice() else {
        panic!("failed: {outcomes:?}");
    };
    assert!(why.contains("Sign out and in again"), "{why}");
}

#[tokio::test]
async fn a_failed_cancel_says_so_and_does_not_watch() {
    let stub = stub_with(ok(json!({ "url": CHECKOUT })), vec![subscribed("active")]);
    stub.lock().unwrap().cancel = (
        StatusCode::BAD_REQUEST,
        json!({"error": {"code": "bad_request", "message": "No active subscription"}}),
    );
    let base = serve(&stub).await;
    let (_, acting) = recording(true);
    let outcomes = run(base, Some("good-token"), BillingAction::Cancel, acting).await;
    assert_eq!(
        outcomes,
        [ActionOutcome::Failed(
            "Your plan could not be cancelled: No active subscription".into()
        )]
    );
}

#[tokio::test]
async fn no_token_fails_without_a_call() {
    let (opened, acting) = recording(true);
    // Nothing listens on port 9: a call would be unavailable instead.
    let outcomes = run(
        "http://127.0.0.1:9".into(),
        None,
        BillingAction::Cancel,
        acting,
    )
    .await;
    let [ActionOutcome::Failed(why)] = outcomes.as_slice() else {
        panic!("failed: {outcomes:?}");
    };
    assert!(why.contains("Sign in to zOS"), "{why}");
    assert!(opened.lock().unwrap().is_empty());
}

#[test]
fn only_plain_https_links_are_safe_to_open() {
    let table = [
        (CHECKOUT, true),
        ("https://checkout.stripe.com/c/pay/x?y=1&z=2#top", true),
        ("https://billing.stripe.com/p/session/x", false),
        ("https://checkout.stripe.com.evil.example/pay", false),
        ("https://checkout.stripe.com@evil.example/pay", false),
        ("https://user@checkout.stripe.com/pay", false),
        ("https://checkout.stripe.com:8080/pay", false),
        ("http://checkout.stripe.com/c", false),
        ("https://", false),
        ("javascript:alert(1)", false),
        ("file:///etc/passwd", false),
        ("https://a.example/ b", false),
        ("https://a.example/\"&calc", false),
        ("https://a.example/`x`", false),
        ("https://a.example/\u{1b}[2J", false),
        ("https://a.example/a|b", false),
        (" https://a.example/", false),
    ];
    for (url, safe) in table {
        assert_eq!(is_safe_link(url, "checkout.stripe.com"), safe, "{url:?}");
    }
    assert!(!is_safe_link(
        &format!("https://checkout.stripe.com/{}", "x".repeat(5000)),
        "checkout.stripe.com"
    ));
}

/// Invoked by the real gateway's loopback fixture, never a deployed gateway.
#[tokio::test]
#[ignore = "run desktop_gateway_provider from the gateway workspace"]
async fn profile_fixture_client() {
    let port: u16 = std::env::var("FIXTURE_PORT").unwrap().parse().unwrap();
    let base = format!("http://127.0.0.1:{port}");
    let alice = std::env::var("FIXTURE_ALICE").unwrap();
    let bob = std::env::var("FIXTURE_BOB").unwrap();
    for (token, balance) in [(&alice, 110), (&bob, 220)] {
        let BillingUpdate::Loaded(snapshot) = super::load(&base, Some(token.clone())).await else {
            panic!("expected a billing snapshot")
        };
        assert_eq!(snapshot.credits.balance_cents, balance);
        assert_eq!(snapshot.transactions[0].amount_cents, balance);
        assert_eq!(snapshot.subscription.plan, "mortal");
        assert!(matches!(
            snapshot.payments,
            aura_ui::events::PaymentsView::Listed { .. }
        ));
    }
    let (opened, acting) = recording(true);
    for (action, outcomes) in [
        (
            BillingAction::Subscribe(PaidPlan::Sage),
            vec![ActionOutcome::Opened, ActionOutcome::Done],
        ),
        (BillingAction::Manage, vec![ActionOutcome::Opened]),
        (BillingAction::Cancel, vec![ActionOutcome::Done]),
    ] {
        assert_eq!(
            run(base.clone(), Some(&alice), action, acting.clone()).await,
            outcomes
        );
    }
    assert_eq!(
        opened.lock().unwrap().as_slice(),
        [
            "https://checkout.stripe.com/c/pay/fixture",
            "https://billing.stripe.com/p/session/fixture"
        ]
    );
}
