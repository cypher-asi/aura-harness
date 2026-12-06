use super::*;
use tempfile::TempDir;
use z_billing_core::{CreditTransaction, UsageEvent, UsageMetric, UsageSource};

fn create_test_store() -> (RocksStore, TempDir) {
    let dir = TempDir::new().unwrap();
    let store = RocksStore::open(dir.path()).unwrap();
    (store, dir)
}

#[test]
// Covers the deprecated `update_balance`, which `RocksStore` still implements.
#[allow(deprecated)]
fn account_crud() {
    let (store, _dir) = create_test_store();
    let user_id = UserId::generate();
    let mut account = Account::new(user_id);
    account.balance_cents = 5000;

    // Create
    store.put_account(&account).unwrap();

    // Read
    let retrieved = store.get_account(&user_id).unwrap().unwrap();
    assert_eq!(retrieved.balance_cents, 5000);

    // Update balance
    let new_balance = store.update_balance(&user_id, -100).unwrap();
    assert_eq!(new_balance, 4900);

    let updated = store.get_account(&user_id).unwrap().unwrap();
    assert_eq!(updated.balance_cents, 4900);
    assert_eq!(updated.lifetime_used_cents, 100);

    // Delete
    store.delete_account(&user_id).unwrap();
    assert!(store.get_account(&user_id).unwrap().is_none());
}

#[test]
fn transaction_operations() {
    let (store, _dir) = create_test_store();
    let user_id = UserId::generate();

    // Create account first
    let account = Account::new(user_id);
    store.put_account(&account).unwrap();

    // Create and store transactions with a delay to ensure different ULID timestamps
    // (ULIDs are generated at creation time, not storage time)
    let tx1 = CreditTransaction::purchase(user_id, 5000, 5000, "Purchase 1".into());
    store.put_transaction(&tx1).unwrap();

    std::thread::sleep(std::time::Duration::from_millis(2)); // Ensure different ULIDs

    let tx2 = CreditTransaction::purchase(user_id, 2500, 7500, "Purchase 2".into());
    store.put_transaction(&tx2).unwrap();

    // Get single transaction
    let retrieved = store.get_transaction(&tx1.id).unwrap().unwrap();
    assert_eq!(retrieved.amount_cents, 5000);

    // List transactions (newest first)
    let transactions = store.list_transactions_by_user(&user_id, 10, 0).unwrap();
    assert_eq!(transactions.len(), 2);
    assert_eq!(transactions[0].description, "Purchase 2"); // Newest first
    assert_eq!(transactions[1].description, "Purchase 1");

    // Pagination
    let page1 = store.list_transactions_by_user(&user_id, 1, 0).unwrap();
    let page2 = store.list_transactions_by_user(&user_id, 1, 1).unwrap();
    assert_eq!(page1.len(), 1);
    assert_eq!(page2.len(), 1);
    assert_eq!(page1[0].description, "Purchase 2");
    assert_eq!(page2[0].description, "Purchase 1");
}

#[test]
fn usage_event_idempotency() {
    let (store, _dir) = create_test_store();
    let user_id = UserId::generate();

    // Create account with balance
    let mut account = Account::new(user_id);
    account.balance_cents = 1000;
    store.put_account(&account).unwrap();

    let event = UsageEvent {
        event_id: "evt_123".to_string(),
        user_id,
        agent_id: None,
        source: UsageSource::AuraRuntime,
        metric: UsageMetric::ApiCalls {
            endpoint: "test".to_string(),
        },
        quantity: 1.0,
        cost_cents: 10,
        timestamp: chrono::Utc::now(),
        metadata: serde_json::Value::Null,
    };

    let tx = CreditTransaction::usage(user_id, 10, 990, "API call".into(), serde_json::json!({}));

    // First call should succeed
    let balance = store.process_usage(&event, &tx).unwrap();
    assert_eq!(balance, 990);

    // Second call should fail with duplicate error
    let result = store.process_usage(&event, &tx);
    assert!(matches!(result, Err(StoreError::DuplicateEvent { .. })));
}

#[test]
fn insufficient_credits() {
    let (store, _dir) = create_test_store();
    let user_id = UserId::generate();

    // Create account with low balance
    let mut account = Account::new(user_id);
    account.balance_cents = 5;
    store.put_account(&account).unwrap();

    let event = UsageEvent {
        event_id: "evt_456".to_string(),
        user_id,
        agent_id: None,
        source: UsageSource::AuraRuntime,
        metric: UsageMetric::ApiCalls {
            endpoint: "test".to_string(),
        },
        quantity: 1.0,
        cost_cents: 100, // More than balance
        timestamp: chrono::Utc::now(),
        metadata: serde_json::Value::Null,
    };

    let tx = CreditTransaction::usage(user_id, 100, 0, "API call".into(), serde_json::json!({}));

    let result = store.process_usage(&event, &tx);
    assert!(matches!(
        result,
        Err(StoreError::InsufficientCredits {
            balance: 5,
            required: 100
        })
    ));
}

#[test]
fn add_credits_with_transaction() {
    let (store, _dir) = create_test_store();
    let user_id = UserId::generate();

    // Create account
    let account = Account::new(user_id);
    store.put_account(&account).unwrap();

    // Add credits
    let tx = CreditTransaction::purchase(user_id, 5000, 5000, "Purchase $50".into());
    let balance = store.add_credits(&user_id, 5000, &tx).unwrap();
    assert_eq!(balance, 5000);

    // Verify account updated
    let account = store.get_account(&user_id).unwrap().unwrap();
    assert_eq!(account.balance_cents, 5000);
    assert_eq!(account.lifetime_purchased_cents, 5000);

    // Verify transaction recorded
    let transactions = store.list_transactions_by_user(&user_id, 10, 0).unwrap();
    assert_eq!(transactions.len(), 1);
}

#[test]
fn has_referral_bonus_returns_false_when_none_exists() {
    let (store, _dir) = create_test_store();
    let user_id = UserId::generate();
    store.put_account(&Account::new(user_id)).unwrap();

    // Other transaction types should not count.
    let tx = CreditTransaction::purchase(user_id, 5000, 5000, "Purchase".into());
    store.put_transaction(&tx).unwrap();

    assert!(!store.has_referral_bonus(&user_id).unwrap());
}

#[test]
fn has_referral_bonus_returns_true_when_one_exists() {
    let (store, _dir) = create_test_store();
    let user_id = UserId::generate();
    store.put_account(&Account::new(user_id)).unwrap();

    let tx = CreditTransaction::referral_bonus(
        user_id,
        500,
        500,
        "Referral bonus — invited by abc".into(),
    );
    store.put_transaction(&tx).unwrap();

    assert!(store.has_referral_bonus(&user_id).unwrap());
}

#[test]
fn has_referral_bonus_scoped_per_user() {
    let (store, _dir) = create_test_store();
    let user_with = UserId::generate();
    let user_without = UserId::generate();
    store.put_account(&Account::new(user_with)).unwrap();
    store.put_account(&Account::new(user_without)).unwrap();

    let tx = CreditTransaction::referral_bonus(user_with, 500, 500, "Referral bonus".into());
    store.put_transaction(&tx).unwrap();

    assert!(store.has_referral_bonus(&user_with).unwrap());
    assert!(!store.has_referral_bonus(&user_without).unwrap());
}
