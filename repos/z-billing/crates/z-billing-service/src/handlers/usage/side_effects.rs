//! What a charge sets off: forwarding to Lago and auto-refill.

use crate::stripe::StripeClient;
use std::time::Duration;
use z_billing_core::{CreditTransaction, UserId};
use z_billing_store::Store;

use super::{UsageMetricRequest, LAGO_INITIAL_BACKOFF_MS, LAGO_MAX_BACKOFF_MS, LAGO_MAX_RETRIES};

/// Forward usage event to Lago for analytics with exponential backoff retry.
pub(super) async fn forward_to_lago_with_retry(
    lago: &crate::lago::LagoClient,
    event_id: &str,
    user_id: &str,
    agent_id: Option<&str>,
    metric: &UsageMetricRequest,
) -> Result<(), crate::lago::client::LagoError> {
    let mut attempt = 0;
    let mut backoff_ms = LAGO_INITIAL_BACKOFF_MS;

    loop {
        match forward_to_lago(lago, event_id, user_id, agent_id, metric).await {
            Ok(()) => return Ok(()),
            Err(e) => {
                attempt += 1;

                if attempt >= LAGO_MAX_RETRIES {
                    tracing::warn!(
                        event_id = %event_id,
                        attempt = %attempt,
                        error = %e,
                        "Lago forwarding failed after max retries"
                    );
                    return Err(e);
                }

                tracing::debug!(
                    event_id = %event_id,
                    attempt = %attempt,
                    backoff_ms = %backoff_ms,
                    error = %e,
                    "Lago forwarding failed, retrying"
                );

                tokio::time::sleep(Duration::from_millis(backoff_ms)).await;

                // Exponential backoff with cap
                backoff_ms = (backoff_ms * 2).min(LAGO_MAX_BACKOFF_MS);
            }
        }
    }
}

/// Forward usage event to Lago for analytics.
pub(super) async fn forward_to_lago(
    lago: &crate::lago::LagoClient,
    event_id: &str,
    user_id: &str,
    agent_id: Option<&str>,
    metric: &UsageMetricRequest,
) -> Result<(), crate::lago::client::LagoError> {
    match metric {
        UsageMetricRequest::LlmTokens {
            provider,
            model,
            input_tokens,
            output_tokens,
        } => {
            lago.send_llm_usage(
                event_id,
                user_id,
                provider,
                model,
                agent_id,
                *input_tokens,
                *output_tokens,
            )
            .await
        }
        UsageMetricRequest::Compute {
            cpu_hours,
            memory_gb_hours,
        } => {
            lago.send_compute_usage(event_id, user_id, agent_id, *cpu_hours, *memory_gb_hours)
                .await
        }
        UsageMetricRequest::ApiCalls { endpoint, count } => {
            // For API calls, we don't currently have a Lago metric defined
            // Could add one if needed
            tracing::debug!(
                event_id = %event_id,
                endpoint = %endpoint,
                count = %count,
                "Skipping Lago forwarding for API calls metric"
            );
            Ok(())
        }
    }
}

/// Trigger an auto-refill purchase via Stripe.
///
/// This function is called when a user's balance drops below their configured
/// auto-refill threshold. It initiates a Stripe payment for the configured
/// refill amount.
pub(super) async fn trigger_auto_refill(
    stripe: Option<&StripeClient>,
    store: &dyn Store,
    user_id: UserId,
    customer_id: Option<String>,
    amount_cents: i64,
) -> Result<(), String> {
    let stripe = stripe.ok_or("Stripe not configured")?;
    let customer_id = customer_id.ok_or("No Stripe customer ID linked to account")?;

    tracing::info!(
        user_id = %user_id,
        customer_id = %customer_id,
        amount_cents = %amount_cents,
        "Triggering auto-refill"
    );

    // Create a payment intent for the auto-refill amount
    // The customer must have a default payment method set up
    let payment = stripe
        .create_auto_refill_payment(&customer_id, amount_cents)
        .await
        .map_err(|e| format!("Failed to create payment: {e}"))?;

    // If payment requires action (e.g., 3DS), we can't auto-complete it
    if payment.status != "succeeded" {
        tracing::warn!(
            user_id = %user_id,
            payment_id = %payment.id,
            status = %payment.status,
            "Auto-refill payment requires additional action"
        );
        return Err(format!(
            "Payment requires additional action (status: {})",
            payment.status
        ));
    }

    // Payment succeeded, add credits to the account
    let account = store
        .get_account(&user_id)
        .map_err(|e| format!("Failed to get account: {e}"))?
        .ok_or("Account not found")?;

    let new_balance = account.balance_cents + amount_cents;
    let tx = CreditTransaction::auto_refill(user_id, amount_cents, new_balance);

    let balance = store
        .add_credits(&user_id, amount_cents, &tx)
        .map_err(|e| format!("Failed to add credits: {e}"))?;

    tracing::info!(
        user_id = %user_id,
        amount_cents = %amount_cents,
        new_balance = %balance,
        transaction_id = %tx.id,
        "Auto-refill completed successfully"
    );

    Ok(())
}
