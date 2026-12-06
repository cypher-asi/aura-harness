//! Stripe checkout and payment events, and resolving a plan or user from an event.

use crate::error::ApiError;
use crate::state::AppState;
use z_billing_core::{CreditTransaction, Plan};

// Stripe webhook handlers

#[allow(
    clippy::cast_precision_loss,
    clippy::too_many_lines,
    reason = "one checkout event's effects, in order; cents shown as dollars"
)]
pub(super) async fn handle_checkout_completed(
    state: &AppState,
    data: &serde_json::Value,
) -> Result<(), ApiError> {
    let mode = data
        .get("mode")
        .and_then(|v| v.as_str())
        .unwrap_or("payment");

    // Subscription checkouts are handled via customer.subscription.created webhook
    // which fires after checkout. Here we just save the stripe_customer_id.
    if mode == "subscription" {
        let user_id_str = data.get("client_reference_id").and_then(|v| v.as_str());
        let customer_id = data.get("customer").and_then(|v| v.as_str());

        if let (Some(uid_str), Some(cid)) = (user_id_str, customer_id) {
            if let Ok(user_id) = uid_str.parse::<z_billing_core::UserId>() {
                let mut account = if let Some(a) = state.store.get_account(&user_id)? {
                    a
                } else {
                    let a = z_billing_core::Account::new(user_id);
                    state.store.put_account(&a)?;
                    a
                };
                account.stripe_customer_id = Some(cid.to_string());
                account.updated_at = chrono::Utc::now();
                state.store.put_account(&account)?;

                tracing::info!(
                    user_id = %uid_str,
                    customer_id = %cid,
                    "Subscription checkout completed — customer ID saved"
                );
            }
        }
        return Ok(());
    }

    // Credit purchase checkout (mode=payment)
    // Extract relevant fields
    let user_id_str = data
        .get("client_reference_id")
        .and_then(|v| v.as_str())
        .ok_or_else(|| ApiError::BadRequest("Missing client_reference_id".into()))?;

    let session_id = data.get("id").and_then(|v| v.as_str()).unwrap_or("unknown");

    let payment_status = data
        .get("payment_status")
        .and_then(|v| v.as_str())
        .unwrap_or("unknown");

    // Only process if payment is complete
    if payment_status != "paid" {
        tracing::info!(
            session_id = %session_id,
            payment_status = %payment_status,
            "Checkout session not paid yet, skipping"
        );
        return Ok(());
    }

    // Get credits amount from metadata
    let credits_amount = data
        .get("metadata")
        .and_then(|m| m.get("credits_amount"))
        .and_then(|v| v.as_str())
        .and_then(|s| s.parse::<i64>().ok())
        .or_else(|| {
            // Fall back to amount_total if metadata not present
            data.get("amount_total").and_then(serde_json::Value::as_i64)
        })
        .unwrap_or(0);

    let amount_total = data
        .get("amount_total")
        .and_then(serde_json::Value::as_i64)
        .unwrap_or(0);

    let payment_intent = data
        .get("payment_intent")
        .and_then(|v| v.as_str())
        .map(String::from);

    tracing::info!(
        user_id = %user_id_str,
        session_id = %session_id,
        credits_amount = %credits_amount,
        amount_total = %amount_total,
        payment_intent = ?payment_intent,
        "Processing checkout completion"
    );

    // Parse user_id
    let user_id = user_id_str
        .parse()
        .map_err(|_| ApiError::BadRequest(format!("Invalid user_id: {user_id_str}")))?;

    // Get account
    let account = state
        .store
        .get_account(&user_id)?
        .ok_or_else(|| ApiError::NotFound(format!("Account not found for user {user_id_str}")))?;

    // Create transaction
    let new_balance = account.balance_cents + credits_amount;
    let tx = CreditTransaction::purchase(
        user_id,
        credits_amount,
        new_balance,
        format!(
            "Purchased ${:.2} credits via Stripe (session: {})",
            amount_total as f64 / 100.0,
            session_id
        ),
    );

    // Add credits
    let balance = state.store.add_credits(&user_id, credits_amount, &tx)?;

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
        credits_added = %credits_amount,
        new_balance = %balance,
        transaction_id = %tx.id,
        "Credits added from Stripe checkout"
    );

    crate::mixpanel::track(
        state.config.mixpanel_token.as_deref(),
        "payment_completed",
        user_id_str,
        serde_json::json!({
            "amount_cents": amount_total,
            "amount_dollars": amount_total as f64 / 100.0,
            "credits_purchased": credits_amount,
            "balance_after": balance,
        }),
    );

    Ok(())
}

pub(super) async fn handle_payment_succeeded(
    _state: &AppState,
    data: &serde_json::Value,
) -> Result<(), ApiError> {
    let payment_intent_id = data.get("id").and_then(|v| v.as_str()).unwrap_or("unknown");

    tracing::info!(
        payment_intent_id = %payment_intent_id,
        "Payment succeeded"
    );

    Ok(())
}

/// Resolve a Plan from a Stripe price ID by checking env vars.
pub(super) fn plan_from_stripe_price_id(price_id: &str) -> Plan {
    let pro_price = std::env::var("STRIPE_PRICE_PRO").unwrap_or_default();
    let pro_legacy = std::env::var("STRIPE_PRICE_PRO_LEGACY").unwrap_or_default();
    let crusader_price = std::env::var("STRIPE_PRICE_CRUSADER").unwrap_or_default();
    let sage_price = std::env::var("STRIPE_PRICE_SAGE").unwrap_or_default();

    if price_id == pro_price || price_id == pro_legacy {
        Plan::Pro
    } else if price_id == crusader_price {
        Plan::Crusader
    } else if price_id == sage_price {
        Plan::Sage
    } else {
        tracing::warn!(price_id = %price_id, "Unknown Stripe price ID, defaulting to Mortal");
        Plan::Mortal
    }
}

/// Resolve the active plan for an invoice from its line items, using the
/// supplied resolver to map a price ID to a `Plan`.
///
/// Picks the line item with the largest positive `amount`. For proration
/// invoices Stripe emits two lines — a positive line for the new period and
/// a negative line for the unused old period — so the largest positive
/// `amount` is the new tier being charged for.
///
/// Reading from the invoice (rather than `account.subscription`) avoids any
/// dependency on `customer.subscription.updated` having been persisted before
/// `invoice.paid` arrives.
pub(super) fn plan_from_invoice_lines_with_resolver<F>(
    data: &serde_json::Value,
    resolver: F,
) -> Option<Plan>
where
    F: Fn(&str) -> Plan,
{
    let lines = data
        .get("lines")
        .and_then(|l| l.get("data"))
        .and_then(|d| d.as_array())?;

    let (_, price_id) = lines
        .iter()
        .filter_map(|line| {
            let amount = line.get("amount").and_then(serde_json::Value::as_i64)?;
            let price_id = line
                .get("price")
                .and_then(|p| p.get("id"))
                .and_then(serde_json::Value::as_str)?;
            Some((amount, price_id))
        })
        .filter(|(amount, _)| *amount > 0)
        .max_by_key(|(amount, _)| *amount)?;

    Some(resolver(price_id))
}

/// Resolve the active plan for an invoice using env-configured Stripe price IDs.
pub(super) fn plan_from_invoice_lines(data: &serde_json::Value) -> Option<Plan> {
    plan_from_invoice_lines_with_resolver(data, plan_from_stripe_price_id)
}

/// Extract user ID from a Stripe subscription or invoice object.
///
/// Tries metadata first, then falls back to looking up the account
/// by the Stripe customer ID (saved during checkout.session.completed).
pub(super) fn extract_user_id(
    data: &serde_json::Value,
    state: &AppState,
) -> Option<z_billing_core::UserId> {
    // Try metadata.user_id on the object itself
    let uid_str = data
        .get("metadata")
        .and_then(|m| m.get("user_id"))
        .and_then(|v| v.as_str())
        // Try subscription_details.metadata (for invoices)
        .or_else(|| {
            data.get("subscription_details")
                .and_then(|d| d.get("metadata"))
                .and_then(|m| m.get("user_id"))
                .and_then(|v| v.as_str())
        });

    if let Some(uid) = uid_str.and_then(|s| s.parse().ok()) {
        return Some(uid);
    }

    // Fallback: look up account by Stripe customer ID
    let customer_id = data.get("customer").and_then(|v| v.as_str())?;
    let account = state
        .store
        .find_account_by_stripe_customer(customer_id)
        .ok()??;
    Some(account.user_id)
}
