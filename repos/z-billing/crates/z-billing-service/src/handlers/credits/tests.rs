use super::grants::{daily_grant_amount, period_already_granted, signup_grant_amount};
use super::*;
use std::sync::{Arc, Mutex};
use z_billing_core::Plan;
use z_billing_store::MemoryStore;

use crate::config::ServiceConfig;

// Env var tests must run sequentially to avoid pollution
static ENV_LOCK: Mutex<()> = Mutex::new(());

#[test]
fn signup_grant_amount_defaults_to_5000() {
    let _lock = ENV_LOCK.lock().unwrap();
    std::env::remove_var("SIGNUP_GRANT_CREDITS");
    assert_eq!(signup_grant_amount(), 5000);
}

#[test]
fn signup_grant_amount_reads_env_var() {
    let _lock = ENV_LOCK.lock().unwrap();
    std::env::set_var("SIGNUP_GRANT_CREDITS", "10000");
    assert_eq!(signup_grant_amount(), 10000);
    std::env::remove_var("SIGNUP_GRANT_CREDITS");
}

#[test]
fn daily_grant_amount_defaults() {
    let _lock = ENV_LOCK.lock().unwrap();
    std::env::remove_var("DAILY_GRANT_MORTAL");
    std::env::remove_var("DAILY_GRANT_PRO");
    std::env::remove_var("DAILY_GRANT_CRUSADER");
    std::env::remove_var("DAILY_GRANT_SAGE");

    assert_eq!(daily_grant_amount(&Plan::Mortal), 50);
    assert_eq!(daily_grant_amount(&Plan::Pro), 100);
    assert_eq!(daily_grant_amount(&Plan::Crusader), 200);
    assert_eq!(daily_grant_amount(&Plan::Sage), 400);
}

#[test]
fn daily_grant_amount_legacy_plans_normalize() {
    let _lock = ENV_LOCK.lock().unwrap();
    std::env::remove_var("DAILY_GRANT_MORTAL");
    std::env::remove_var("DAILY_GRANT_PRO");

    // Legacy Free maps to Mortal
    assert_eq!(daily_grant_amount(&Plan::Free), 50);
    // Legacy Standard maps to Pro
    assert_eq!(daily_grant_amount(&Plan::Standard), 100);
}

#[test]
fn daily_grant_amount_reads_env_vars() {
    let _lock = ENV_LOCK.lock().unwrap();
    std::env::remove_var("DAILY_GRANT_MORTAL");
    std::env::set_var("DAILY_GRANT_MORTAL", "75");
    assert_eq!(daily_grant_amount(&Plan::Mortal), 75);
    std::env::remove_var("DAILY_GRANT_MORTAL");
}

#[test]
fn daily_grant_amount_ignores_invalid_env_var() {
    let _lock = ENV_LOCK.lock().unwrap();
    std::env::set_var("DAILY_GRANT_MORTAL", "not_a_number");
    assert_eq!(daily_grant_amount(&Plan::Mortal), 50);
    std::env::remove_var("DAILY_GRANT_MORTAL");
}

#[test]
fn referral_grant_amount_defaults_to_5000() {
    let _lock = ENV_LOCK.lock().unwrap();
    std::env::remove_var("REFERRAL_GRANT_CREDITS");
    assert_eq!(referral_grant_amount(), 5000);
}

// ----- period_already_granted (monthly double-grant guard) -----

fn ts(secs: i64) -> chrono::DateTime<chrono::Utc> {
    chrono::DateTime::from_timestamp(secs, 0).expect("valid timestamp")
}

#[test]
fn period_already_granted_open_period_with_grant_skips() {
    // Current period still open and already granted this period → skip.
    // This is the bug fix: the backstop must not re-grant a period that
    // invoice.paid (or an earlier backstop) has already covered.
    let now = ts(1_000_000);
    let period_end = ts(1_100_000); // after now → period still open
    assert!(period_already_granted(now, period_end, 12_000));
}

#[test]
fn period_already_granted_open_period_no_grant_allows() {
    // Open period with no allowance yet → allow (backstop for a dropped invoice).
    let now = ts(1_000_000);
    let period_end = ts(1_100_000);
    assert!(!period_already_granted(now, period_end, 0));
}

#[test]
fn period_already_granted_ended_period_allows_backstop() {
    // Period already ended (a renewal we have not processed yet) → allow,
    // even if the ended period had a grant, so a genuinely dropped renewal
    // is still covered by the backstop.
    let now = ts(1_000_000);
    let period_end = ts(900_000); // before now → period ended
    assert!(!period_already_granted(now, period_end, 12_000));
    assert!(!period_already_granted(now, period_end, 0));
}

#[test]
fn period_already_granted_boundary_end_equals_now_allows() {
    // end == now is treated as ended (not strictly greater than now) → allow.
    let now = ts(1_000_000);
    assert!(!period_already_granted(now, now, 12_000));
}

// ----- try_monthly_allowance end-to-end (store-backed) -----
// Reproduces the exact double-grant scenario against a store.

fn memory_state() -> AppState {
    AppState::new(Arc::new(MemoryStore::new()), ServiceConfig::default())
}

fn crusader_account_open_period(
    now: chrono::DateTime<chrono::Utc>,
    period_end: chrono::DateTime<chrono::Utc>,
) -> z_billing_core::Account {
    use z_billing_core::{Account, Subscription, SubscriptionStatus, UserId};
    let mut account = Account::new(UserId::generate());
    account.signup_grant_at = Some(now - chrono::Duration::days(60));
    // 31 days since last grant → the 30-day timer has elapsed (bug precondition).
    account.last_monthly_grant_at = Some(now - chrono::Duration::days(31));
    account.subscription = Some(Subscription {
        plan: Plan::Crusader,
        status: SubscriptionStatus::Active,
        current_period_start: now - chrono::Duration::days(31),
        current_period_end: period_end,
        lago_subscription_id: String::new(),
        stripe_subscription_id: Some("sub_test".to_string()),
        created_at: now - chrono::Duration::days(90),
    });
    account
}

/// Store the account with one monthly allowance already in its period;
/// returns the stored account.
async fn stored_with_allowance(
    state: &AppState,
    account: &z_billing_core::Account,
) -> z_billing_core::Account {
    let user_id = account.user_id;
    state.store.put_account(account).await.unwrap();
    let tx = CreditTransaction::monthly_allowance(user_id, 12_000, 0);
    state.store.add_credits(&tx).await.unwrap();
    state.store.get_account(&user_id).await.unwrap().unwrap()
}

#[tokio::test]
async fn try_monthly_allowance_skips_when_open_period_already_granted() {
    let state = memory_state();
    let now = chrono::Utc::now();
    // Period still OPEN (ends in 5 days) and already granted this period.
    let account = crusader_account_open_period(now, now + chrono::Duration::days(5));
    let account = stored_with_allowance(&state, &account).await;
    let before = account.balance_cents;

    let result = try_monthly_allowance(&state, &account).await.unwrap();
    assert_eq!(
        result, None,
        "must not re-grant an already-granted open period"
    );
    let after = state
        .store
        .get_account(&account.user_id)
        .await
        .unwrap()
        .unwrap();
    assert_eq!(after.balance_cents, before, "balance must be unchanged");
}

#[tokio::test]
async fn try_monthly_allowance_grants_backstop_when_period_ended() {
    let state = memory_state();
    let now = chrono::Utc::now();
    // Period ENDED (renewal not processed) — the genuine dropped-invoice case.
    // Even a grant recorded against the ended period must not block the backstop.
    let account = crusader_account_open_period(now, now - chrono::Duration::days(1));
    let account = stored_with_allowance(&state, &account).await;
    let before = account.balance_cents;

    let result = try_monthly_allowance(&state, &account).await.unwrap();
    assert_eq!(
        result,
        Some(before + 12_000),
        "backstop must still cover a dropped renewal"
    );
    // A second call, with the stale account, grants nothing.
    assert_eq!(try_monthly_allowance(&state, &account).await.unwrap(), None);
    let after = state
        .store
        .get_account(&account.user_id)
        .await
        .unwrap()
        .unwrap();
    assert_eq!(after.balance_cents, before + 12_000);
}

#[tokio::test]
async fn try_daily_grant_grants_once_per_day_even_with_a_stale_account() {
    let state = memory_state();
    let now = chrono::Utc::now();
    let mut account = z_billing_core::Account::new(z_billing_core::UserId::generate());
    account.signup_grant_at = Some(now - chrono::Duration::days(2));
    state.store.put_account(&account).await.unwrap();

    let first = try_daily_grant(&state, &account).await.unwrap();
    assert!(first.is_some());
    // `account` still says no grant today; the store's guard refuses.
    assert_eq!(try_daily_grant(&state, &account).await.unwrap(), None);
}
