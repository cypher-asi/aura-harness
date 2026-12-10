//! Signup, daily and monthly credit grants.
//!
//! Each grant is one guarded store credit ([`CreditGuard`]): the store
//! checks the grant's stamp and sets it under the account's lock, so a
//! grant happens at most once however many requests race. The checks
//! here before the credit only skip the store call on the common path.

use std::sync::Arc;

use axum::extract::State;
use axum::Json;
use chrono::{DateTime, NaiveTime, Utc};
use serde::Deserialize;
use z_billing_core::{Account, CreditTransaction, Plan, UserId};
use z_billing_store::{CreditGuard, CreditRequest};

use crate::config::ServiceScope;
use crate::error::ApiError;
use crate::state::AppState;

/// How long after a monthly allowance the lazy backstop may grant again.
const MONTHLY_INTERVAL_DAYS: i64 = 30;

/// An integer setting from the environment, else `default`.
pub(super) fn env_amount(name: &str, default: i64) -> i64 {
    std::env::var(name)
        .ok()
        .and_then(|v| v.parse().ok())
        .unwrap_or(default)
}

/// The signup grant (`SIGNUP_GRANT_CREDITS`, default 5000 credits = $50).
pub(super) fn signup_grant_amount() -> i64 {
    env_amount("SIGNUP_GRANT_CREDITS", 5000)
}

/// Parse a user ID from a request body.
pub(super) fn parse_user_id(raw: &str, what: &str) -> Result<UserId, ApiError> {
    raw.parse()
        .map_err(|_| ApiError::BadRequest(format!("Invalid {what}")))
}

// ============================================================================
// Signup Grant
// ============================================================================

/// Request body for the signup grant endpoint.
#[derive(Debug, Deserialize)]
pub struct SignupGrantRequest {
    /// The user ID to grant signup credits to.
    pub user_id: String,
    /// Whether this user has a ZERO Pro subscription.
    #[serde(default)]
    pub is_zero_pro: bool,
    /// The user ID of who referred this user (for deferred referral credits).
    #[serde(default)]
    pub referred_by: Option<String>,
}

/// Grant one-time signup credits to a new user.
///
/// Idempotent: a user who already received it gets `granted: false`
/// (`reason: already_granted`). Requires service auth (`X-API-Key`).
pub async fn signup_grant(
    State(state): State<Arc<AppState>>,
    auth: crate::auth::ServiceAuth,
    Json(body): Json<SignupGrantRequest>,
) -> Result<Json<serde_json::Value>, ApiError> {
    auth.require(ServiceScope::Grants)?;
    let user_id = parse_user_id(&body.user_id, "user ID")?;
    let account = state.store.get_or_create_account(&user_id).await?;
    let amount = signup_grant_amount();
    let granted = if account.signup_grant_at.is_none() && amount > 0 {
        let tx = CreditTransaction::signup_grant(user_id, amount, 0);
        let request = CreditRequest::guarded(tx, CreditGuard::SignupOnce);
        state.store.credit(&request).await?
    } else {
        None
    };
    let Some(balance) = granted else {
        return Ok(Json(serde_json::json!({
            "granted": false,
            "reason": "already_granted",
            "balance_cents": account.balance_cents,
        })));
    };
    record_signup_profile(&state, &user_id, &body).await?;
    state.broadcast_balance(&user_id, balance);
    tracing::info!(user_id = %user_id, amount_cents = %amount, new_balance = %balance, "Signup credit grant issued");
    Ok(Json(serde_json::json!({
        "granted": true,
        "amount_cents": amount,
        "balance_cents": balance,
    })))
}

/// Store the ZERO Pro flag and the referrer the signup came with.
async fn record_signup_profile(
    state: &AppState,
    user_id: &UserId,
    body: &SignupGrantRequest,
) -> Result<(), ApiError> {
    state.store.get_or_create_account(user_id).await?;
    let profile = |a: &mut Account| {
        a.is_zero_pro = body.is_zero_pro;
        a.referred_by.clone_from(&body.referred_by);
    };
    state.store.edit_account(user_id, &profile).await?;
    Ok(())
}

// ============================================================================
// Daily Grant
// ============================================================================

/// Daily grant amount based on plan tier (`DAILY_GRANT_<PLAN>`).
pub(super) fn daily_grant_amount(plan: &Plan) -> i64 {
    match plan.normalized() {
        Plan::Pro => env_amount("DAILY_GRANT_PRO", 100), // $1.00
        Plan::Crusader => env_amount("DAILY_GRANT_CRUSADER", 200), // $2.00
        Plan::Sage => env_amount("DAILY_GRANT_SAGE", 400), // $4.00
        // Mortal, and anything `normalized()` leaves unmapped.
        _ => env_amount("DAILY_GRANT_MORTAL", 50), // $0.50
    }
}

/// The start of today, UTC.
fn today_start(now: DateTime<Utc>) -> DateTime<Utc> {
    now.date_naive().and_time(NaiveTime::MIN).and_utc()
}

/// Issue today's daily grant if the account hasn't had it.
///
/// Returns the new balance if a grant was issued. Credits appear on first
/// use of the day and don't carry over. Only accounts that received their
/// signup grant get daily grants.
pub async fn try_daily_grant(state: &AppState, account: &Account) -> Result<Option<i64>, ApiError> {
    let day_start = today_start(Utc::now());
    let guard = CreditGuard::DailyOnce { day_start };
    if account.signup_grant_at.is_none()
        || account.last_daily_grant_at.is_some_and(|t| t >= day_start)
    {
        return Ok(None);
    }
    let plan = account.current_plan();
    let amount = daily_grant_amount(&plan);
    if amount <= 0 {
        return Ok(None);
    }
    let tx = CreditTransaction::daily_grant(account.user_id, amount, 0);
    let Some(balance) = state
        .store
        .credit(&CreditRequest::guarded(tx, guard))
        .await?
    else {
        return Ok(None);
    };
    state.broadcast_balance(&account.user_id, balance);
    tracing::info!(user_id = %account.user_id, plan = ?plan, amount_cents = %amount, new_balance = %balance, "Daily credit grant issued");
    Ok(Some(balance))
}

// ============================================================================
// Monthly Allowance
// ============================================================================

/// Whether the lazy monthly backstop must skip because the current billing
/// period has already received a monthly allowance.
///
/// The 30-day timer in [`try_monthly_allowance`] can elapse before a billing
/// cycle longer than 30 days rolls over. Without this guard an active user
/// could receive the monthly allowance twice for the same period: once from
/// this backstop just before renewal and again from the renewal's `invoice.paid`.
///
/// Only applies while the stored period is still open (`period_end > now`). Once
/// the period has ended — a renewal we have not processed yet — the backstop is
/// allowed to fire so a genuinely dropped renewal is still covered.
pub(super) fn period_already_granted(
    now: DateTime<Utc>,
    period_end: DateTime<Utc>,
    granted_in_period_cents: i64,
) -> bool {
    period_end > now && granted_in_period_cents > 0
}

/// Issue the monthly allowance if the last one was 30 or more days ago.
///
/// Returns the new balance if a grant was issued.
pub async fn try_monthly_allowance(
    state: &AppState,
    account: &Account,
) -> Result<Option<i64>, ApiError> {
    let now = Utc::now();
    let cutoff = now - chrono::Duration::days(MONTHLY_INTERVAL_DAYS);
    if account.signup_grant_at.is_none()
        || account.last_monthly_grant_at.is_some_and(|t| t > cutoff)
    {
        return Ok(None);
    }
    let plan = account.current_plan();
    let amount = plan.monthly_credits();
    if amount <= 0 || current_period_granted(state, account, now).await? {
        return Ok(None);
    }
    let tx = CreditTransaction::monthly_allowance(account.user_id, amount, 0);
    let guard = CreditGuard::MonthlyAfter { cutoff };
    let Some(balance) = state
        .store
        .credit(&CreditRequest::guarded(tx, guard))
        .await?
    else {
        return Ok(None);
    };
    state.broadcast_balance(&account.user_id, balance);
    tracing::info!(user_id = %account.user_id, plan = ?plan, amount_cents = %amount, new_balance = %balance, "Monthly credit allowance granted");
    Ok(Some(balance))
}

/// Whether the subscription's open billing period already got its
/// allowance (see [`period_already_granted`]). Only runs on the rare path,
/// more than 30 days after the last grant.
async fn current_period_granted(
    state: &AppState,
    account: &Account,
    now: DateTime<Utc>,
) -> Result<bool, ApiError> {
    let Some(sub) = account.subscription.as_ref() else {
        return Ok(false);
    };
    let granted = state
        .store
        .sum_monthly_allowance_since(&account.user_id, sub.current_period_start)
        .await?;
    Ok(period_already_granted(now, sub.current_period_end, granted))
}

/// Run the lazy monthly and daily grants for an account and return it with
/// its balance after them.
pub async fn apply_lazy_grants(state: &AppState, account: Account) -> Result<Account, ApiError> {
    let mut account = account;
    if try_monthly_allowance(state, &account).await?.is_some() {
        if let Some(refreshed) = state.store.get_account(&account.user_id).await? {
            account = refreshed;
        }
    }
    if let Some(balance) = try_daily_grant(state, &account).await? {
        account.balance_cents = balance;
    }
    Ok(account)
}

// ============================================================================
// Explicit daily grant
// ============================================================================

/// Request body for the daily grant endpoint.
#[derive(Debug, Deserialize)]
pub struct DailyGrantRequest {
    /// The user ID to grant daily credits to.
    pub user_id: String,
}

/// Explicitly trigger a daily grant for a user.
///
/// Idempotent — safe to call multiple times per day.
/// Requires service-to-service auth via `X-API-Key` header.
pub async fn daily_grant(
    State(state): State<Arc<AppState>>,
    auth: crate::auth::ServiceAuth,
    Json(body): Json<DailyGrantRequest>,
) -> Result<Json<serde_json::Value>, ApiError> {
    auth.require(ServiceScope::Grants)?;
    let user_id = parse_user_id(&body.user_id, "user ID")?;
    let account = state
        .store
        .get_account(&user_id)
        .await?
        .ok_or_else(|| ApiError::NotFound("Account not found".into()))?;
    match try_daily_grant(&state, &account).await? {
        Some(balance) => Ok(Json(serde_json::json!({
            "granted": true,
            "amount_cents": daily_grant_amount(&account.current_plan()),
            "balance_cents": balance,
        }))),
        None => Ok(Json(serde_json::json!({
            "granted": false,
            "reason": "already_granted_today",
            "balance_cents": account.balance_cents,
        }))),
    }
}
