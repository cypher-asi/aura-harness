//! Auto-refill against a mock Stripe, on `MemoryStore` and on a real
//! Postgres (`z_billing_store::testing::TestDb`, skipped without one).

use std::sync::Arc;
use std::time::Duration;

use wiremock::matchers::{method, path};
use wiremock::{Mock, MockServer, Request, ResponseTemplate};
use z_billing_core::{Account, AutoRefill, TransactionType, UserId};
use z_billing_store::Store;

use super::refill;
use crate::config::ServiceConfig;
use crate::state::AppState;
use crate::stripe::StripeClient;

/// One service instance on `store`, charging through the mock Stripe.
fn instance(store: &Arc<dyn Store>, stripe: &MockServer) -> AppState {
    let mut state = AppState::new(Arc::clone(store), ServiceConfig::default());
    let client = StripeClient::with_base_url("sk_test_mock", None, stripe.uri()).unwrap();
    state.stripe = Some(Arc::new(client));
    state
}

/// A stored account with a zero balance that refills 2500 below 500.
async fn refillable_account(store: &Arc<dyn Store>) -> UserId {
    let mut account = Account::new(UserId::generate());
    account.stripe_customer_id = Some("cus_refill".into());
    account.auto_refill = Some(AutoRefill {
        enabled: true,
        trigger_below_cents: 500,
        refill_amount_cents: 2500,
    });
    store.put_account(&account).await.unwrap();
    account.user_id
}

fn succeeded() -> ResponseTemplate {
    ResponseTemplate::new(200).set_body_json(serde_json::json!({
        "id": "pi_refill", "amount": 2500, "currency": "usd", "status": "succeeded",
    }))
}

fn stripe_error(status: u16, error_type: &str) -> ResponseTemplate {
    ResponseTemplate::new(status).set_body_json(serde_json::json!({
        "error": { "type": error_type, "message": "mock" },
    }))
}

/// Mount `response` for the next `times` payment intents (all, if `None`).
async fn answer(stripe: &MockServer, response: ResponseTemplate, times: Option<u64>) {
    let mut mock = Mock::given(method("POST"))
        .and(path("/payment_intents"))
        .respond_with(response);
    if let Some(times) = times {
        mock = mock.up_to_n_times(times);
    }
    mock.mount(stripe).await;
}

/// The `Idempotency-Key` of each payment intent Stripe received.
async fn charge_keys(stripe: &MockServer) -> Vec<String> {
    let requests: Vec<Request> = stripe.received_requests().await.unwrap_or_default();
    requests
        .iter()
        .map(|r| {
            let key = r
                .headers
                .get("idempotency-key")
                .expect("an Idempotency-Key");
            key.to_str().unwrap().to_string()
        })
        .collect()
}

async fn refill_rows(store: &Arc<dyn Store>, user_id: &UserId) -> usize {
    let rows = store.list_transactions_by_user(user_id, 100, 0).await;
    rows.unwrap()
        .iter()
        .filter(|tx| tx.transaction_type == TransactionType::AutoRefill)
        .count()
}

async fn balance(store: &Arc<dyn Store>, user_id: &UserId) -> i64 {
    let account = store.get_account(user_id).await.unwrap().unwrap();
    account.balance_cents
}

/// Two instances on one store, ten refills at once: one charge, one
/// credit. Before the database claim each instance charged.
async fn two_instances_charge_once(store: Arc<dyn Store>) {
    let stripe = MockServer::start().await;
    answer(
        &stripe,
        succeeded().set_delay(Duration::from_millis(200)),
        None,
    )
    .await;
    let instances = [instance(&store, &stripe), instance(&store, &stripe)];
    let user_id = refillable_account(&store).await;
    let runs: Vec<_> = (0..10)
        .map(|i| {
            let state = instances[i % 2].clone();
            tokio::spawn(async move { refill(&state, user_id).await })
        })
        .collect();
    for run in runs {
        run.await.unwrap();
    }
    assert_eq!(charge_keys(&stripe).await.len(), 1);
    assert_eq!(refill_rows(&store, &user_id).await, 1);
    assert_eq!(balance(&store, &user_id).await, 2500);
}

/// Unknown outcomes (500s) are retried with the same key, now and on the
/// next refill, until Stripe answers; the refill is credited once.
async fn an_unknown_charge_is_retried_with_its_key(store: Arc<dyn Store>) {
    let stripe = MockServer::start().await;
    answer(&stripe, stripe_error(500, "api_error"), Some(3)).await;
    answer(&stripe, succeeded(), None).await;
    let state = instance(&store, &stripe);
    let user_id = refillable_account(&store).await;
    refill(&state, user_id).await;
    assert_eq!(charge_keys(&stripe).await.len(), 2, "one retry");
    assert_eq!(balance(&store, &user_id).await, 0);
    refill(&state, user_id).await;
    let keys = charge_keys(&stripe).await;
    assert_eq!(keys.len(), 4);
    assert!(keys.iter().all(|k| k == &keys[0]), "{keys:?}");
    assert_eq!(refill_rows(&store, &user_id).await, 1);
    assert_eq!(balance(&store, &user_id).await, 2500);
}

/// A declined card isn't retried, and the next refill gets a new key, so
/// Stripe doesn't replay the decline.
async fn a_declined_charge_moves_to_a_new_key(store: Arc<dyn Store>) {
    let stripe = MockServer::start().await;
    answer(&stripe, stripe_error(402, "card_error"), None).await;
    let state = instance(&store, &stripe);
    let user_id = refillable_account(&store).await;
    refill(&state, user_id).await;
    refill(&state, user_id).await;
    let keys = charge_keys(&stripe).await;
    assert_eq!(keys.len(), 2);
    assert_ne!(keys[0], keys[1]);
    assert_eq!(refill_rows(&store, &user_id).await, 0);
}

/// One `#[tokio::test]` per scenario and store.
macro_rules! on_both_stores {
    ($($name:ident),* $(,)?) => {
        mod memory {
            $(
                #[tokio::test(flavor = "multi_thread", worker_threads = 4)]
                async fn $name() {
                    super::$name(Arc::new(z_billing_store::MemoryStore::new())).await;
                }
            )*
            use std::sync::Arc;
        }

        mod postgres {
            $(
                #[tokio::test(flavor = "multi_thread", worker_threads = 4)]
                async fn $name() {
                    let Some(db) = z_billing_store::testing::TestDb::create().await.unwrap() else {
                        return;
                    };
                    super::$name(db.store()).await;
                    db.drop_schema().await.unwrap();
                }
            )*
        }
    };
}

on_both_stores!(
    two_instances_charge_once,
    an_unknown_charge_is_retried_with_its_key,
    a_declined_charge_moves_to_a_new_key,
);
