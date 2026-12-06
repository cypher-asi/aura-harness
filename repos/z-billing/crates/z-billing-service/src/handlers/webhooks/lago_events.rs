//! Lago webhook events.

use crate::error::ApiError;
use crate::state::AppState;
use z_billing_core::{CreditTransaction, Plan, UserId};

/// The plan a Lago plan code names; unknown codes are Mortal.
fn plan_from_lago_code(plan_code: Option<&str>) -> Plan {
    match plan_code {
        // `standard` is the legacy name of Pro.
        Some("pro" | "plan_pro" | "standard" | "plan_standard") => Plan::Pro,
        Some("crusader" | "plan_crusader") => Plan::Crusader,
        Some("sage" | "plan_sage") => Plan::Sage,
        Some(code) => {
            tracing::warn!(plan_code = %code, "Unknown plan code, treating as Mortal");
            Plan::Mortal
        }
        None => Plan::Mortal,
    }
}

/// Grant the plan's monthly credits when a Lago subscription starts. The
/// webhook claim makes a redelivery a no-op.
pub(super) async fn handle_lago_subscription_started(
    state: &AppState,
    data: &serde_json::Value,
) -> Result<(), ApiError> {
    let subscription = data.get("subscription");
    let field = |name: &str| {
        subscription
            .and_then(|s| s.get(name))
            .and_then(serde_json::Value::as_str)
    };
    let plan_code = field("plan_code");
    tracing::info!(external_customer_id = ?field("external_customer_id"), plan_code = ?plan_code, lago_subscription_id = ?field("lago_id"), "Lago subscription started");

    let user_id_str = field("external_customer_id").ok_or_else(|| {
        ApiError::BadRequest("Missing external_customer_id in subscription".into())
    })?;
    let user_id: UserId = user_id_str
        .parse()
        .map_err(|_| ApiError::BadRequest(format!("Invalid user_id: {user_id_str}")))?;
    let plan = plan_from_lago_code(plan_code);
    let monthly_credits = plan.monthly_credits();
    if monthly_credits <= 0 {
        tracing::debug!(user_id = %user_id, plan_code = ?plan_code, "Plan has no monthly credits to grant");
        return Ok(());
    }

    state.store.get_or_create_account(&user_id).await?;
    let plan_name = format!("{plan:?}");
    let tx = CreditTransaction::subscription_grant(user_id, monthly_credits, 0, &plan_name);
    let balance = state.store.add_credits(&tx).await?;
    state.broadcast_balance(&user_id, balance);
    tracing::info!(user_id = %user_id, plan = ?plan, credits_granted = %monthly_credits, new_balance = %balance, transaction_id = %tx.id, "Monthly subscription credits granted");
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
pub(super) fn handle_lago_subscription_terminated(data: &serde_json::Value) {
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
}

pub(super) fn handle_lago_invoice_created(data: &serde_json::Value) {
    let invoice_id = data
        .get("invoice")
        .and_then(|i| i.get("lago_id"))
        .and_then(|v| v.as_str());

    tracing::info!(
        invoice_id = ?invoice_id,
        "Lago invoice created"
    );
}

pub(super) fn handle_lago_usage_threshold(data: &serde_json::Value) {
    let subscription_id = data
        .get("subscription")
        .and_then(|s| s.get("lago_id"))
        .and_then(|v| v.as_str());

    tracing::info!(
        subscription_id = ?subscription_id,
        "Lago usage threshold reached"
    );
}
