//! Grant guards: each guarded grant goes through once, however many race.

use std::sync::Arc;

use chrono::{Duration, Utc};
use z_billing_core::{CreditTransaction, UserId};
use z_billing_store::{CreditGuard, CreditRequest, Store};

use super::race;
use crate::fixtures::new_account;

/// Race 20 credits of 10 under `guard`; returns how many went through.
async fn race_grant(
    store: &Arc<dyn Store>,
    user_id: UserId,
    guard: CreditGuard,
    make: fn(UserId) -> CreditTransaction,
) -> usize {
    let results = race(store, 20, move |store, _| async move {
        let request = CreditRequest::guarded(make(user_id), guard);
        store.credit(&request).await.unwrap()
    })
    .await;
    results.iter().filter(|r| r.is_some()).count()
}

fn signup(user_id: UserId) -> CreditTransaction {
    CreditTransaction::signup_grant(user_id, 10, 0)
}

fn daily(user_id: UserId) -> CreditTransaction {
    CreditTransaction::daily_grant(user_id, 10, 0)
}

fn monthly(user_id: UserId) -> CreditTransaction {
    CreditTransaction::monthly_allowance(user_id, 10, 0)
}

fn referral(user_id: UserId) -> CreditTransaction {
    CreditTransaction::referral_bonus(user_id, 10, 0, "referral".into())
}

pub async fn each_guard_grants_once_under_contention(store: Arc<dyn Store>) {
    let user_id = new_account(&store).await;
    let day_start = Utc::now() - Duration::hours(1);
    let daily_guard = CreditGuard::DailyOnce { day_start };
    // Daily and monthly grants wait for the signup grant.
    assert_eq!(race_grant(&store, user_id, daily_guard, daily).await, 0);
    assert_eq!(
        race_grant(&store, user_id, CreditGuard::SignupOnce, signup).await,
        1
    );
    assert_eq!(race_grant(&store, user_id, daily_guard, daily).await, 1);
    let cutoff = Utc::now() - Duration::days(30);
    let monthly_guard = CreditGuard::MonthlyAfter { cutoff };
    assert_eq!(race_grant(&store, user_id, monthly_guard, monthly).await, 1);
    let referral_guard = CreditGuard::ReferralOnce;
    assert_eq!(
        race_grant(&store, user_id, referral_guard, referral).await,
        1
    );
    assert!(store.has_referral_bonus(&user_id).await.unwrap());

    let account = store.get_account(&user_id).await.unwrap().unwrap();
    assert_eq!(account.balance_cents, 40);
    assert_eq!(account.lifetime_granted_cents, 40);
    assert!(account.last_daily_grant_at.is_some_and(|t| t >= day_start));
    assert!(account.last_monthly_grant_at.is_some());
    let rows = store
        .list_transactions_by_user(&user_id, 100, 0)
        .await
        .unwrap();
    assert_eq!(rows.len(), 4);

    // A renewal always goes through and moves the monthly clock.
    let renewal = CreditRequest::guarded(monthly(user_id), CreditGuard::MonthlyRenewal);
    assert_eq!(store.credit(&renewal).await.unwrap(), Some(50));
}

pub async fn the_referral_cap_holds_under_contention(store: Arc<dyn Store>) {
    let user_id = new_account(&store).await;
    let cap = CreditGuard::ReferralsBelow { max: 3 };
    assert_eq!(race_grant(&store, user_id, cap, referral).await, 3);
    assert_eq!(race_grant(&store, user_id, cap, referral).await, 0);
    let once = CreditGuard::ReferralOnce;
    assert_eq!(race_grant(&store, user_id, once, referral).await, 0);
    let account = store.get_account(&user_id).await.unwrap().unwrap();
    assert_eq!(account.balance_cents, 30);
}
