//! Stripe checkout and payment events, and resolving a plan or user from an event.

use z_billing_core::{CreditTransaction, Plan, UserId};

use super::str_field;
use crate::error::ApiError;
use crate::state::{format_cents, AppState};

/// `checkout.session.completed`: a subscription checkout links the Stripe
/// customer to the account; a paid credit purchase adds its credits.
pub(super) async fn handle_checkout_completed(
    state: &AppState,
    data: &serde_json::Value,
) -> Result<(), ApiError> {
    if str_field(data, "mode") == Some("subscription") {
        // The subscription itself arrives as customer.subscription.created.
        return link_subscription_customer(state, data).await;
    }
    let user_id_str = str_field(data, "client_reference_id")
        .ok_or_else(|| ApiError::BadRequest("Missing client_reference_id".into()))?;
    let session_id = str_field(data, "id").unwrap_or("unknown");
    let payment_status = str_field(data, "payment_status").unwrap_or("unknown");
    if payment_status != "paid" {
        tracing::info!(session_id = %session_id, payment_status = %payment_status, "Checkout session not paid yet, skipping");
        return Ok(());
    }
    let user_id: UserId = user_id_str
        .parse()
        .map_err(|_| ApiError::BadRequest(format!("Invalid user_id: {user_id_str}")))?;
    let purchase = CheckoutPurchase::from_session(data);
    if purchase.credits <= 0 {
        tracing::warn!(session_id = %session_id, credits = %purchase.credits, "Paid checkout without a credit amount, skipping");
        return Ok(());
    }
    credit_purchase(state, user_id, session_id, &purchase).await
}

/// Save the Stripe customer of a subscription checkout on the account.
async fn link_subscription_customer(
    state: &AppState,
    data: &serde_json::Value,
) -> Result<(), ApiError> {
    let user_id = str_field(data, "client_reference_id").and_then(|s| s.parse::<UserId>().ok());
    let (Some(user_id), Some(customer_id)) = (user_id, str_field(data, "customer")) else {
        return Ok(());
    };
    let mut account = state.store.get_or_create_account(&user_id).await?;
    account.stripe_customer_id = Some(customer_id.to_string());
    account.updated_at = chrono::Utc::now();
    state.store.put_account(&account).await?;
    tracing::info!(user_id = %user_id, customer_id = %customer_id, "Subscription checkout completed — customer ID saved");
    Ok(())
}

/// What a paid credit checkout bought.
struct CheckoutPurchase {
    /// Credits to add: `metadata.credits_amount`, else the amount paid.
    credits: i64,
    /// Cents paid.
    amount_total: i64,
}

impl CheckoutPurchase {
    fn from_session(data: &serde_json::Value) -> Self {
        let amount_total = data
            .get("amount_total")
            .and_then(serde_json::Value::as_i64)
            .unwrap_or(0);
        let credits = data
            .get("metadata")
            .and_then(|m| str_field(m, "credits_amount"))
            .and_then(|s| s.parse::<i64>().ok())
            .unwrap_or(amount_total);
        Self {
            credits,
            amount_total,
        }
    }
}

/// Add a paid checkout's credits. An account that doesn't exist yet is
/// created: the money was taken, so the credits must land.
async fn credit_purchase(
    state: &AppState,
    user_id: UserId,
    session_id: &str,
    purchase: &CheckoutPurchase,
) -> Result<(), ApiError> {
    state.store.get_or_create_account(&user_id).await?;
    let description = format!(
        "Purchased {} credits via Stripe (session: {session_id})",
        format_cents(purchase.amount_total)
    );
    let tx = CreditTransaction::purchase(user_id, purchase.credits, 0, description);
    let balance = state.store.add_credits(&tx).await?;
    state.broadcast_balance(&user_id, balance);
    tracing::info!(user_id = %user_id, session_id = %session_id, credits_added = %purchase.credits, new_balance = %balance, transaction_id = %tx.id, "Credits added from Stripe checkout");
    track_payment(state, user_id, purchase, balance);
    Ok(())
}

#[allow(
    clippy::cast_precision_loss,
    reason = "analytics value; cents stay far below 2^52"
)]
fn track_payment(state: &AppState, user_id: UserId, purchase: &CheckoutPurchase, balance: i64) {
    crate::mixpanel::track(
        state.config.mixpanel_token.as_deref(),
        "payment_completed",
        &user_id.to_string(),
        serde_json::json!({
            "amount_cents": purchase.amount_total,
            "amount_dollars": purchase.amount_total as f64 / 100.0,
            "credits_purchased": purchase.credits,
            "balance_after": balance,
        }),
    );
}

/// `payment_intent.succeeded`: logged only; credits come from checkout
/// and auto-refill.
pub(super) fn handle_payment_succeeded(data: &serde_json::Value) {
    let payment_intent_id = str_field(data, "id").unwrap_or("unknown");
    tracing::info!(payment_intent_id = %payment_intent_id, "Payment succeeded");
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

/// Extract the user ID from a Stripe subscription or invoice object.
///
/// Tries metadata first, then falls back to looking up the account
/// by the Stripe customer ID (saved during checkout.session.completed).
pub(super) async fn extract_user_id(
    data: &serde_json::Value,
    state: &AppState,
) -> Result<Option<UserId>, ApiError> {
    let from_metadata = data
        .get("metadata")
        .and_then(|m| str_field(m, "user_id"))
        // Invoices carry it in subscription_details.metadata.
        .or_else(|| {
            data.get("subscription_details")
                .and_then(|d| d.get("metadata"))
                .and_then(|m| str_field(m, "user_id"))
        })
        .and_then(|s| s.parse().ok());
    if from_metadata.is_some() {
        return Ok(from_metadata);
    }
    let Some(customer_id) = str_field(data, "customer") else {
        return Ok(None);
    };
    let account = state
        .store
        .find_account_by_stripe_customer(customer_id)
        .await?;
    Ok(account.map(|a| a.user_id))
}
