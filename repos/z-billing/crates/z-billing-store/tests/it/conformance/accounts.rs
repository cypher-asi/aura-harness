//! Accounts: round trips, insert-only creation, profile-only updates.

use std::sync::Arc;

use chrono::Duration;
use z_billing_core::{Account, CreditTransaction, Plan, UserId};
use z_billing_store::{CreditRequest, Store, StoreError};

use super::race;
use crate::fixtures::{fixed_time, full_account, funded_account, json, new_account};

pub async fn account_round_trips(store: Arc<dyn Store>) {
    let account = full_account();
    store.put_account(&account).await.unwrap();
    let stored = store.get_account(&account.user_id).await.unwrap().unwrap();
    assert_eq!(json(&stored), json(&account));

    let bare = Account::new(UserId::generate());
    store.put_account(&bare).await.unwrap();
    let stored = store.get_account(&bare.user_id).await.unwrap().unwrap();
    assert!(stored.subscription.is_none());
    assert!(stored.auto_refill.is_none());
    assert!(store
        .get_account(&UserId::generate())
        .await
        .unwrap()
        .is_none());
}

pub async fn create_account_inserts_only_once(store: Arc<dyn Store>) {
    let user_id = funded_account(&store, 700).await;
    let mut again = Account::new(user_id);
    again.balance_cents = 99_999;
    assert!(!store.create_account(&again).await.unwrap());
    let stored = store.get_account(&user_id).await.unwrap().unwrap();
    assert_eq!(stored.balance_cents, 700);
}

pub async fn put_account_leaves_money_and_stamps_alone(store: Arc<dyn Store>) {
    let user_id = new_account(&store).await;
    let stale = store.get_account(&user_id).await.unwrap().unwrap();
    let tx = CreditTransaction::signup_grant(user_id, 500, 0);
    let grant = CreditRequest::guarded(tx, z_billing_store::CreditGuard::SignupOnce);
    assert_eq!(store.credit(&grant).await.unwrap(), Some(500));

    // A stale copy written back: its zero balance and empty stamps must
    // not undo the grant, but its profile fields are written.
    let mut profile = full_account();
    profile.user_id = user_id;
    profile.balance_cents = stale.balance_cents;
    profile.signup_grant_at = None;
    profile.last_daily_grant_at = None;
    store.put_account(&profile).await.unwrap();

    let stored = store.get_account(&user_id).await.unwrap().unwrap();
    assert_eq!(stored.balance_cents, 500);
    assert_eq!(stored.lifetime_granted_cents, 500);
    assert_eq!(stored.lifetime_used_cents, 0);
    assert!(stored.signup_grant_at.is_some());
    assert_eq!(stored.current_plan(), Plan::Crusader);
    assert_eq!(stored.stripe_customer_id, profile.stripe_customer_id);
    assert!(stored.is_zero_pro);
    assert_eq!(stored.updated_at, fixed_time() + Duration::hours(3));
}

pub async fn get_or_create_account_is_safe_under_contention(store: Arc<dyn Store>) {
    let user_id = UserId::generate();
    let accounts = race(&store, 20, move |store, _| async move {
        store.get_or_create_account(&user_id).await.unwrap()
    })
    .await;
    let created_at = accounts[0].created_at;
    assert!(accounts.iter().all(|a| a.created_at == created_at));
    assert_eq!(accounts[0].balance_cents, 0);
}

pub async fn finds_an_account_by_stripe_customer(store: Arc<dyn Store>) {
    let account = full_account();
    store.put_account(&account).await.unwrap();
    let customer = account.stripe_customer_id.clone().unwrap();
    let found = store
        .find_account_by_stripe_customer(&customer)
        .await
        .unwrap()
        .unwrap();
    assert_eq!(found.user_id, account.user_id);
    let missing = store.find_account_by_stripe_customer("cus_none").await;
    assert!(missing.unwrap().is_none());
}

pub async fn delete_account_refuses_history(store: Arc<dyn Store>) {
    let missing = store.delete_account(&UserId::generate()).await;
    assert!(matches!(missing, Err(StoreError::NotFound { .. })));

    let funded = funded_account(&store, 100).await;
    let refused = store.delete_account(&funded).await;
    assert!(matches!(refused, Err(StoreError::HasHistory { .. })));
    assert!(store.get_account(&funded).await.unwrap().is_some());

    let clean = new_account(&store).await;
    store.delete_account(&clean).await.unwrap();
    assert!(store.get_account(&clean).await.unwrap().is_none());
}
