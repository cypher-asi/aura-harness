//! Lago webhook events.

use crate::error::ApiError;
use crate::state::AppState;
use z_billing_core::{CreditTransaction, Plan};

// Lago webhook handlers

pub(super) async fn handle_lago_subscription_started(
    state: &AppState,
    data: &serde_json::Value,
) -> Result<(), ApiError> {
    let subscription = data.get("subscription");

    let external_customer_id = subscription
        .and_then(|s| s.get("external_customer_id"))
        .and_then(|v| v.as_str());

    let plan_code = subscription
        .and_then(|s| s.get("plan_code"))
        .and_then(|v| v.as_str());

    let lago_subscription_id = subscription
        .and_then(|s| s.get("lago_id"))
        .and_then(|v| v.as_str());

    tracing::info!(
        external_customer_id = ?external_customer_id,
        plan_code = ?plan_code,
        lago_subscription_id = ?lago_subscription_id,
        "Lago subscription started"
    );

    // Parse user_id from external_customer_id
    let user_id_str = external_customer_id.ok_or_else(|| {
        ApiError::BadRequest("Missing external_customer_id in subscription".into())
    })?;

    let user_id = user_id_str
        .parse()
        .map_err(|_| ApiError::BadRequest(format!("Invalid user_id: {user_id_str}")))?;

    // Determine plan from plan_code
    let plan = match plan_code {
        // `standard` is the legacy name of Pro.
        Some("pro" | "plan_pro" | "standard" | "plan_standard") => Plan::Pro,
        Some("crusader" | "plan_crusader") => Plan::Crusader,
        Some("sage" | "plan_sage") => Plan::Sage,
        Some(code) => {
            tracing::warn!(plan_code = %code, "Unknown plan code, treating as Mortal");
            Plan::Mortal
        }
        None => Plan::Mortal,
    };

    // Get monthly credits for this plan
    let monthly_credits = plan.monthly_credits();

    if monthly_credits == 0 {
        tracing::debug!(
            user_id = %user_id_str,
            plan_code = ?plan_code,
            "Plan has no monthly credits to grant"
        );
        return Ok(());
    }

    // Get or create account
    let account = if let Some(acc) = state.store.get_account(&user_id)? {
        acc
    } else {
        tracing::warn!(
            user_id = %user_id_str,
            "Account not found for Lago subscription, creating new account"
        );
        let new_account = z_billing_core::Account::new(user_id);
        state.store.put_account(&new_account)?;
        new_account
    };

    // Create transaction for subscription credits
    let new_balance = account.balance_cents + monthly_credits;
    let plan_name = format!("{plan:?}");
    let tx =
        CreditTransaction::subscription_grant(user_id, monthly_credits, new_balance, &plan_name);

    // Add credits
    let balance = state.store.add_credits(&user_id, monthly_credits, &tx)?;

    // Broadcast balance update to WebSocket clients
    #[allow(clippy::cast_precision_loss)]
    let _ = state.balance_tx.send(
        serde_json::json!({
            "type": "balance.updated",
            "userId": user_id_str,
            "balanceCents": balance,
            "balanceFormatted": format!("${:.2}", balance as f64 / 100.0),
        })
        .to_string(),
    );

    tracing::info!(
        user_id = %user_id_str,
        plan = ?plan,
        credits_granted = %monthly_credits,
        new_balance = %balance,
        transaction_id = %tx.id,
        "Monthly subscription credits granted"
    );

    Ok(())
}

/// Handle Lago subscription termination.
///
/// # Current Behavior
///
/// This handler logs the subscription termination. Since credits are granted
/// at subscription start (via `handle_lago_subscription_started`), termination
/// does not automatically revoke credits - users keep their remaining balance.
///
/// # Design Decision
///
/// Credits are not revoked on cancellation because:
/// 1. Users may have purchased additional credits beyond their subscription grant
/// 2. It provides a better user experience (no surprise credit loss)
/// 3. Remaining credits will naturally deplete through usage
///
/// If credit revocation is needed, implement logic to:
/// - Calculate and revoke only the pro-rated unused subscription credits
/// - Preserve any purchased credits
pub(super) async fn handle_lago_subscription_terminated(
    _state: &AppState,
    data: &serde_json::Value,
) -> Result<(), ApiError> {
    let external_customer_id = data
        .get("subscription")
        .and_then(|s| s.get("external_customer_id"))
        .and_then(|v| v.as_str());

    // NOTE: We intentionally do not revoke credits on termination.
    // Users keep their remaining balance until depleted through usage.
    tracing::info!(
        external_customer_id = ?external_customer_id,
        "Lago subscription terminated (credits retained)"
    );

    Ok(())
}

pub(super) async fn handle_lago_invoice_created(
    _state: &AppState,
    data: &serde_json::Value,
) -> Result<(), ApiError> {
    let invoice_id = data
        .get("invoice")
        .and_then(|i| i.get("lago_id"))
        .and_then(|v| v.as_str());

    tracing::info!(
        invoice_id = ?invoice_id,
        "Lago invoice created"
    );

    Ok(())
}

pub(super) async fn handle_lago_usage_threshold(
    _state: &AppState,
    data: &serde_json::Value,
) -> Result<(), ApiError> {
    let subscription_id = data
        .get("subscription")
        .and_then(|s| s.get("lago_id"))
        .and_then(|v| v.as_str());

    tracing::info!(
        subscription_id = ?subscription_id,
        "Lago usage threshold reached"
    );

    Ok(())
}
