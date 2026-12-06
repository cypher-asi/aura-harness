//! Auto-refill claims: one claim at a time, one credit per refill, and
//! the idempotency key that keeps a retry from charging twice.

use std::sync::Arc;

use chrono::{TimeDelta, Utc};
use z_billing_core::{Account, AutoRefill, CreditTransaction, TransactionType, UserId};
use z_billing_store::{RefillClaim, RefillOutcome, Store, StoreError, AUTO_REFILL_CLAIM_TTL};

use super::race;
use crate::fixtures::fixed_time;

/// A stored account with a zero balance, a Stripe customer and refills
/// of 2500 below 500.
async fn refillable_account(store: &Arc<dyn Store>) -> UserId {
    let mut account = Account::new(UserId::generate());
    account.stripe_customer_id = Some(format!("cus_{}", account.user_id));
    account.auto_refill = Some(AutoRefill {
        enabled: true,
        trigger_below_cents: 500,
        refill_amount_cents: 2500,
    });
    store.put_account(&account).await.unwrap();
    account.user_id
}

fn paid(claim: &RefillClaim) -> RefillOutcome {
    RefillOutcome::Paid(CreditTransaction::auto_refill(
        claim.user_id,
        claim.amount_cents,
        0,
    ))
}

async fn refill_rows(store: &Arc<dyn Store>, user_id: &UserId) -> usize {
    let rows = store
        .list_transactions_by_user(user_id, 100, 0)
        .await
        .unwrap();
    rows.iter()
        .filter(|tx| tx.transaction_type == TransactionType::AutoRefill)
        .count()
}

pub async fn concurrent_refill_claims_have_one_winner(store: Arc<dyn Store>) {
    let user_id = refillable_account(&store).await;
    let claims = race(&store, 20, move |store, _| async move {
        store
            .claim_auto_refill(&user_id, fixed_time())
            .await
            .unwrap()
    })
    .await;
    let winners: Vec<_> = claims.into_iter().flatten().collect();
    assert_eq!(winners.len(), 1);
    assert_eq!(winners[0].amount_cents, 2500);
    assert_eq!(
        winners[0].stripe_customer_id,
        format!("cus_{user_id}"),
        "the claim names the customer to charge"
    );
}

pub async fn a_paid_refill_is_credited_once(store: Arc<dyn Store>) {
    let user_id = refillable_account(&store).await;
    let claim = store
        .claim_auto_refill(&user_id, fixed_time())
        .await
        .unwrap()
        .unwrap();
    // Two finishers of the same refill (a takeover after a slow charge).
    let finished = race(&store, 2, {
        let claim = claim.clone();
        move |store, _| {
            let claim = claim.clone();
            async move {
                let outcome = paid(&claim);
                store.finish_auto_refill(&claim, &outcome).await.unwrap()
            }
        }
    })
    .await;
    assert_eq!(finished.iter().flatten().collect::<Vec<_>>(), vec![&2500]);
    let account = store.get_account(&user_id).await.unwrap().unwrap();
    assert_eq!(account.balance_cents, 2500);
    assert_eq!(account.lifetime_purchased_cents, 2500);
    assert_eq!(refill_rows(&store, &user_id).await, 1);
    // Paid and above the trigger: nothing is due.
    let none = store.claim_auto_refill(&user_id, fixed_time()).await;
    assert!(none.unwrap().is_none());
}

pub async fn only_an_unknown_refill_keeps_its_key(store: Arc<dyn Store>) {
    let user_id = refillable_account(&store).await;
    let now = fixed_time();
    let first = store
        .claim_auto_refill(&user_id, now)
        .await
        .unwrap()
        .unwrap();
    store
        .finish_auto_refill(&first, &RefillOutcome::Unknown)
        .await
        .unwrap();
    // The amount setting changes; the retry still asks Stripe the same.
    store
        .edit_account(&user_id, &|a| {
            if let Some(r) = a.auto_refill.as_mut() {
                r.refill_amount_cents = 1000;
            }
        })
        .await
        .unwrap();
    let retry = store
        .claim_auto_refill(&user_id, now)
        .await
        .unwrap()
        .unwrap();
    assert_eq!(retry, first);
    store
        .finish_auto_refill(&retry, &RefillOutcome::Declined)
        .await
        .unwrap();
    let next = store
        .claim_auto_refill(&user_id, now)
        .await
        .unwrap()
        .unwrap();
    assert_ne!(next.idempotency_key(), first.idempotency_key());
    assert_eq!(next.amount_cents, 1000);
    assert_eq!(refill_rows(&store, &user_id).await, 0);
    // A finisher of an older refill writes nothing.
    let stale = store.finish_auto_refill(&first, &paid(&first)).await;
    assert_eq!(stale.unwrap(), None);
    assert_eq!(refill_rows(&store, &user_id).await, 0);
}

pub async fn stale_refill_claims_can_be_retaken(store: Arc<dyn Store>) {
    let user_id = refillable_account(&store).await;
    let now = Utc::now();
    let claim = store
        .claim_auto_refill(&user_id, now)
        .await
        .unwrap()
        .unwrap();
    let held = now + AUTO_REFILL_CLAIM_TTL - TimeDelta::seconds(1);
    assert!(store
        .claim_auto_refill(&user_id, held)
        .await
        .unwrap()
        .is_none());
    let expired = now + AUTO_REFILL_CLAIM_TTL + TimeDelta::seconds(1);
    let retaken = store.claim_auto_refill(&user_id, expired).await.unwrap();
    assert_eq!(retaken, Some(claim));
}

pub async fn refill_claims_check_their_inputs(store: Arc<dyn Store>) {
    let missing = store
        .claim_auto_refill(&UserId::generate(), fixed_time())
        .await;
    assert!(matches!(missing, Err(StoreError::NotFound { .. })));
    let user_id = refillable_account(&store).await;
    let claim = store
        .claim_auto_refill(&user_id, fixed_time())
        .await
        .unwrap()
        .unwrap();
    let wrong = CreditTransaction::auto_refill(user_id, claim.amount_cents + 1, 0);
    let refused = store
        .finish_auto_refill(&claim, &RefillOutcome::Paid(wrong))
        .await;
    assert!(matches!(refused, Err(StoreError::InvalidAmount { .. })));
    assert_eq!(refill_rows(&store, &user_id).await, 0);
}
