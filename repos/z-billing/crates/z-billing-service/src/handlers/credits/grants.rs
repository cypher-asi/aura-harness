//! Signup, daily and monthly credit grants.

use crate::error::ApiError;
use crate::state::AppState;
use axum::extract::State;
use axum::Json;
use serde::Deserialize;
use std::sync::Arc;
use z_billing_core::CreditTransaction;
use z_billing_store::Store;

// ============================================================================
// Signup Grant
// ============================================================================

/// Default signup grant amount if env var is not set (5000 credits = $50).
pub(super) fn signup_grant_amount() -> i64 {
    std::env::var("SIGNUP_GRANT_CREDITS")
        .ok()
        .and_then(|v| v.parse().ok())
        .unwrap_or(5000)
}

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
/// Idempotent: if the user has already received a signup grant, returns
/// `granted: false`. Uses `signup_grant_at` timestamp on the account for
/// O(1) duplicate detection.
///
/// Requires service-to-service auth via `X-API-Key` header.
pub async fn signup_grant(
    State(state): State<Arc<AppState>>,
    _auth: crate::auth::ServiceAuth,
    Json(body): Json<SignupGrantRequest>,
) -> Result<Json<serde_json::Value>, ApiError> {
    let user_id = body
        .user_id
        .parse()
        .map_err(|_| ApiError::BadRequest("Invalid user ID".into()))?;

    let amount = signup_grant_amount();

    // Get or create account
    let account = if let Some(a) = state.store.get_account(&user_id)? {
        a
    } else {
        let new_account = z_billing_core::Account::new(user_id);
        state.store.put_account(&new_account)?;
        new_account
    };

    // Check if already granted
    if account.signup_grant_at.is_some() {
        return Ok(Json(serde_json::json!({
            "granted": false,
            "reason": "already_granted",
            "balance_cents": account.balance_cents,
        })));
    }

    // Grant credits
    let new_balance = account.balance_cents + amount;
    let tx = CreditTransaction::signup_grant(user_id, amount, new_balance);

    let balance = state.store.add_credits(&user_id, amount, &tx)?;

    // Mark signup grant as issued and store referral + Zero Pro status
    let mut updated = state.store.get_account(&user_id)?.unwrap_or(account);
    updated.signup_grant_at = Some(chrono::Utc::now());
    updated.is_zero_pro = body.is_zero_pro;
    updated.referred_by.clone_from(&body.referred_by);
    updated.updated_at = chrono::Utc::now();
    state.store.put_account(&updated)?;

    // Broadcast balance update
    #[allow(clippy::cast_precision_loss)]
    let _ = state.balance_tx.send(
        serde_json::json!({
            "type": "balance.updated",
            "userId": user_id.to_string(),
            "balanceCents": balance,
            "balanceFormatted": format!("${:.2}", balance as f64 / 100.0),
        })
        .to_string(),
    );

    tracing::info!(
        user_id = %user_id,
        amount_cents = %amount,
        new_balance = %balance,
        "Signup credit grant issued"
    );

    Ok(Json(serde_json::json!({
        "granted": true,
        "amount_cents": amount,
        "balance_cents": balance,
    })))
}

// ============================================================================
// Daily Grant
// ============================================================================

/// Daily grant amount based on plan tier.
pub(super) fn daily_grant_amount(plan: &z_billing_core::Plan) -> i64 {
    let normalized = plan.normalized();
    let env_key = match normalized {
        z_billing_core::Plan::Pro => "DAILY_GRANT_PRO",
        z_billing_core::Plan::Crusader => "DAILY_GRANT_CRUSADER",
        z_billing_core::Plan::Sage => "DAILY_GRANT_SAGE",
        // Mortal, and anything `normalized()` leaves unmapped.
        _ => "DAILY_GRANT_MORTAL",
    };
    let default = match normalized {
        z_billing_core::Plan::Pro => 100,      // $1.00
        z_billing_core::Plan::Crusader => 200, // $2.00
        z_billing_core::Plan::Sage => 400,     // $4.00
        _ => 50,                               // Mortal: $0.50
    };
    std::env::var(env_key)
        .ok()
        .and_then(|v| v.parse().ok())
        .unwrap_or(default)
}

/// Check if the account is eligible for a daily grant and issue it if so.
///
/// Returns the new balance if a grant was issued, or None if not eligible.
/// Uses the lazy approach: credits are granted on first use of the day.
/// Previous days' unused daily credits are NOT carried over — you only get
/// today's grant when you show up.
///
/// This function is safe to call from multiple code paths — the
/// `last_daily_grant_at` check prevents double-grants within the same day.
pub fn try_daily_grant(
    store: &dyn Store,
    balance_tx: &tokio::sync::broadcast::Sender<String>,
    account: &z_billing_core::Account,
) -> Result<Option<i64>, ApiError> {
    // Only activate daily grants for users who have received their signup grant.
    // This prevents existing users from getting surprise credits on deploy.
    if account.signup_grant_at.is_none() {
        return Ok(None);
    }

    let today = chrono::Utc::now().date_naive();

    // Check if already granted today
    if let Some(last_grant) = account.last_daily_grant_at {
        if last_grant.date_naive() >= today {
            return Ok(None);
        }
    }

    let plan = account.current_plan();
    let amount = daily_grant_amount(&plan);
    if amount <= 0 {
        return Ok(None);
    }

    let user_id = account.user_id;
    let new_balance = account.balance_cents + amount;
    let tx = CreditTransaction::daily_grant(user_id, amount, new_balance);

    let balance = store.add_credits(&user_id, amount, &tx)?;

    // Update last_daily_grant_at
    let mut updated = store
        .get_account(&user_id)?
        .unwrap_or_else(|| account.clone());
    updated.last_daily_grant_at = Some(chrono::Utc::now());
    updated.updated_at = chrono::Utc::now();
    store.put_account(&updated)?;

    // Broadcast balance update
    #[allow(clippy::cast_precision_loss)]
    let _ = balance_tx.send(
        serde_json::json!({
            "type": "balance.updated",
            "userId": user_id.to_string(),
            "balanceCents": balance,
            "balanceFormatted": format!("${:.2}", balance as f64 / 100.0),
        })
        .to_string(),
    );

    tracing::info!(
        user_id = %user_id,
        plan = ?plan,
        amount_cents = %amount,
        new_balance = %balance,
        "Daily credit grant issued"
    );

    Ok(Some(balance))
}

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
    now: chrono::DateTime<chrono::Utc>,
    period_end: chrono::DateTime<chrono::Utc>,
    granted_in_period_cents: i64,
) -> bool {
    period_end > now && granted_in_period_cents > 0
}

/// Check if the account is eligible for a monthly credit allowance and issue it if so.
///
/// Returns the new balance if a grant was issued, or None if not eligible.
/// Checks `last_monthly_grant_at` — grants if it's been more than 30 days.
pub fn try_monthly_allowance(
    store: &dyn Store,
    balance_tx: &tokio::sync::broadcast::Sender<String>,
    account: &z_billing_core::Account,
) -> Result<Option<i64>, ApiError> {
    // Only activate monthly grants for users who have received their signup grant.
    if account.signup_grant_at.is_none() {
        return Ok(None);
    }

    let now = chrono::Utc::now();

    // Check if already granted this month (within last 30 days)
    if let Some(last_grant) = account.last_monthly_grant_at {
        let days_since = (now - last_grant).num_days();
        if days_since < 30 {
            return Ok(None);
        }
    }

    let plan = account.current_plan();
    let amount = plan.monthly_credits();
    if amount <= 0 {
        return Ok(None);
    }

    // Guard against a second grant within the same billing period. The 30-day
    // check above can pass while a >30-day billing cycle has not yet rolled
    // over, in which case the renewal's invoice.paid would grant again for the
    // same period. This query only runs on the rare path (>30 days since the
    // last grant), so the hot path is unaffected.
    if let Some(sub) = account.subscription.as_ref() {
        let granted =
            store.sum_monthly_allowance_since(&account.user_id, sub.current_period_start)?;
        if period_already_granted(now, sub.current_period_end, granted) {
            return Ok(None);
        }
    }

    let user_id = account.user_id;
    let new_balance = account.balance_cents + amount;
    let tx = CreditTransaction::monthly_allowance(user_id, amount, new_balance);

    let balance = store.add_credits(&user_id, amount, &tx)?;

    // Update last_monthly_grant_at
    let mut updated = store
        .get_account(&user_id)?
        .unwrap_or_else(|| account.clone());
    updated.last_monthly_grant_at = Some(now);
    updated.updated_at = now;
    store.put_account(&updated)?;

    // Broadcast balance update
    #[allow(clippy::cast_precision_loss)]
    let _ = balance_tx.send(
        serde_json::json!({
            "type": "balance.updated",
            "userId": user_id.to_string(),
            "balanceCents": balance,
            "balanceFormatted": format!("${:.2}", balance as f64 / 100.0),
        })
        .to_string(),
    );

    tracing::info!(
        user_id = %user_id,
        plan = ?plan,
        amount_cents = %amount,
        new_balance = %balance,
        "Monthly credit allowance granted"
    );

    Ok(Some(balance))
}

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
    _auth: crate::auth::ServiceAuth,
    Json(body): Json<DailyGrantRequest>,
) -> Result<Json<serde_json::Value>, ApiError> {
    let user_id = body
        .user_id
        .parse()
        .map_err(|_| ApiError::BadRequest("Invalid user ID".into()))?;

    let account = state
        .store
        .get_account(&user_id)?
        .ok_or_else(|| ApiError::NotFound("Account not found".into()))?;

    match try_daily_grant(state.store.as_ref(), &state.balance_tx, &account)? {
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
