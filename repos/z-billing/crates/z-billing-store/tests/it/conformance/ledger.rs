//! The ledger: credits, usage debits and their queries.

use std::sync::Arc;

use chrono::Duration;
use z_billing_core::{CreditTransaction, TransactionType, UserId};
use z_billing_store::{CreditRequest, Store, StoreError};

use super::race;
use crate::fixtures::{fixed_time, funded_account, json, new_account, usage};

pub async fn credit_writes_ledger_and_counters(store: Arc<dyn Store>) {
    let user_id = new_account(&store).await;
    // The caller's `balance_after_cents` is replaced by the real one.
    let purchase = CreditTransaction::purchase(user_id, 1000, -1, "buy".into());
    let bonus = CreditTransaction::bonus(user_id, 250, -1, "gift".into());
    assert_eq!(store.add_credits(&purchase).await.unwrap(), 1000);
    assert_eq!(store.add_credits(&bonus).await.unwrap(), 1250);

    let account = store.get_account(&user_id).await.unwrap().unwrap();
    assert_eq!(account.balance_cents, 1250);
    assert_eq!(account.lifetime_purchased_cents, 1000);
    assert_eq!(account.lifetime_granted_cents, 250);

    let stored = store.get_transaction(&purchase.id).await.unwrap().unwrap();
    let mut expected = purchase.clone();
    expected.balance_after_cents = 1000;
    assert_eq!(stored.id, expected.id);
    assert_eq!(stored.transaction_type, TransactionType::Purchase);
    assert_eq!(stored.balance_after_cents, 1000);
    assert_eq!(stored.description, "buy");
    let bonus_row = store.get_transaction(&bonus.id).await.unwrap().unwrap();
    assert_eq!(bonus_row.balance_after_cents, 1250);
}

pub async fn credit_rejects_bad_requests(store: Arc<dyn Store>) {
    let user_id = new_account(&store).await;
    for amount in [0, -5] {
        let tx = CreditTransaction::bonus(user_id, amount, 0, "bad".into());
        let result = store.credit(&CreditRequest::always(tx)).await;
        assert!(
            matches!(result, Err(StoreError::InvalidAmount { .. })),
            "{amount}"
        );
    }
    let nobody = CreditTransaction::bonus(UserId::generate(), 5, 0, "x".into());
    let result = store.credit(&CreditRequest::always(nobody)).await;
    assert!(matches!(result, Err(StoreError::NotFound { .. })));
    let account = store.get_account(&user_id).await.unwrap().unwrap();
    assert_eq!(account.balance_cents, 0);
}

pub async fn usage_debits_once_per_event(store: Arc<dyn Store>) {
    let user_id = funded_account(&store, 1000).await;
    let (event, tx) = usage(user_id, "evt-once", 300);
    assert_eq!(store.process_usage(&event, &tx).await.unwrap(), 700);
    let again = store.process_usage(&event, &tx).await;
    assert!(matches!(again, Err(StoreError::DuplicateEvent { .. })));

    let account = store.get_account(&user_id).await.unwrap().unwrap();
    assert_eq!(account.balance_cents, 700);
    assert_eq!(account.lifetime_used_cents, 300);
    let stored = store.get_usage_event("evt-once").await.unwrap().unwrap();
    assert_eq!(json(&stored), json(&event));
    let row = store.get_transaction(&tx.id).await.unwrap().unwrap();
    assert_eq!((row.amount_cents, row.balance_after_cents), (-300, 700));

    let (negative, tx) = usage(user_id, "evt-negative", -1);
    let result = store.process_usage(&negative, &tx).await;
    assert!(matches!(result, Err(StoreError::InvalidAmount { .. })));
}

pub async fn insufficient_credits_write_nothing(store: Arc<dyn Store>) {
    let user_id = funded_account(&store, 100).await;
    let (event, tx) = usage(user_id, "evt-too-much", 101);
    let result = store.process_usage(&event, &tx).await;
    assert!(matches!(
        result,
        Err(StoreError::InsufficientCredits {
            balance: 100,
            required: 101
        })
    ));
    assert!(store
        .get_usage_event("evt-too-much")
        .await
        .unwrap()
        .is_none());
    assert!(store.get_transaction(&tx.id).await.unwrap().is_none());
    // The event ID is free again once the balance allows it.
    let (event, tx) = usage(user_id, "evt-too-much", 100);
    assert_eq!(store.process_usage(&event, &tx).await.unwrap(), 0);

    let (orphan, tx) = usage(UserId::generate(), "evt-orphan", 1);
    let result = store.process_usage(&orphan, &tx).await;
    assert!(matches!(result, Err(StoreError::NotFound { .. })));
}

pub async fn concurrent_debits_never_overdraw(store: Arc<dyn Store>) {
    let user_id = funded_account(&store, 1000).await;
    let results = race(&store, 30, move |store, i| async move {
        let (event, tx) = usage(user_id, &format!("evt-{user_id}-{i}"), 50);
        store.process_usage(&event, &tx).await
    })
    .await;
    let ok = results.iter().filter(|r| r.is_ok()).count();
    let short = results
        .iter()
        .filter(|r| matches!(r, Err(StoreError::InsufficientCredits { .. })))
        .count();
    assert_eq!((ok, short), (20, 10));
    let account = store.get_account(&user_id).await.unwrap().unwrap();
    assert_eq!(account.balance_cents, 0);
    assert_eq!(account.lifetime_used_cents, 1000);
    let rows = store
        .list_transactions_by_user(&user_id, 100, 0)
        .await
        .unwrap();
    assert_eq!(rows.len(), 21);
    assert!(rows.iter().all(|r| r.balance_after_cents >= 0));
}

pub async fn concurrent_duplicate_usage_debits_once(store: Arc<dyn Store>) {
    let user_id = funded_account(&store, 1000).await;
    let results = race(&store, 20, move |store, _| async move {
        let (event, tx) = usage(user_id, &format!("evt-dup-{user_id}"), 10);
        store.process_usage(&event, &tx).await
    })
    .await;
    let ok = results.iter().filter(|r| r.is_ok()).count();
    let duplicate = results
        .iter()
        .filter(|r| matches!(r, Err(StoreError::DuplicateEvent { .. })))
        .count();
    assert_eq!((ok, duplicate), (1, 19));
    let account = store.get_account(&user_id).await.unwrap().unwrap();
    assert_eq!(account.balance_cents, 990);
}

pub async fn ledger_queries_filter_and_page(store: Arc<dyn Store>) {
    let user_id = new_account(&store).await;
    let other = funded_account(&store, 5).await;
    let mut ids = Vec::new();
    for day in 0..3 {
        let mut tx = CreditTransaction::monthly_allowance(user_id, 100, 0);
        tx.created_at = fixed_time() + Duration::days(day);
        ids.push(tx.id);
        store.add_credits(&tx).await.unwrap();
    }
    let since = fixed_time() + Duration::days(1);
    let total = store
        .sum_monthly_allowance_since(&user_id, since)
        .await
        .unwrap();
    assert_eq!(total, 200);
    assert_eq!(
        store
            .sum_monthly_allowance_since(&other, since)
            .await
            .unwrap(),
        0
    );

    let page = store
        .list_transactions_by_user(&user_id, 2, 0)
        .await
        .unwrap();
    assert_eq!(
        page.iter().map(|t| t.id).collect::<Vec<_>>(),
        [ids[2], ids[1]]
    );
    let rest = store
        .list_transactions_by_user(&user_id, 2, 2)
        .await
        .unwrap();
    assert_eq!(rest.iter().map(|t| t.id).collect::<Vec<_>>(), [ids[0]]);
}
