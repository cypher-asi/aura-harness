//! What a charge sets off: forwarding to Lago and auto-refill. Both run
//! in the background; their failures are logged and never fail the charge.

use std::time::Duration;

use z_billing_core::{Account, CreditTransaction, UserId};

use super::{UsageMetricRequest, LAGO_INITIAL_BACKOFF_MS, LAGO_MAX_BACKOFF_MS, LAGO_MAX_RETRIES};
use crate::state::AppState;

/// Forward usage to Lago if configured (with retries).
pub(super) fn maybe_forward_to_lago(
    state: &AppState,
    event_id: &str,
    user_id: UserId,
    agent_id: Option<&str>,
    metric: &UsageMetricRequest,
) {
    let Some(lago) = state.lago.clone() else {
        return;
    };
    let event_id = event_id.to_string();
    let user_id = user_id.to_string();
    let agent_id = agent_id.map(String::from);
    let metric = metric.clone();
    tokio::spawn(async move {
        let sent =
            forward_to_lago_with_retry(&lago, &event_id, &user_id, agent_id.as_deref(), &metric)
                .await;
        if let Err(e) = sent {
            tracing::error!(event_id = %event_id, error = %e, "Failed to forward usage to Lago after all retries");
        }
    });
}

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
            let usage = crate::lago::LlmTokenUsage {
                provider,
                model,
                agent_id,
                input_tokens: *input_tokens,
                output_tokens: *output_tokens,
            };
            lago.send_llm_usage(event_id, user_id, &usage).await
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

/// Start an auto-refill when the charge left the balance below the
/// account's threshold.
///
/// At most one refill per user runs at a time in this process
/// (`AppState::refills_in_flight`): a burst of usage under the threshold
/// charges the card once. With several instances, two could still both
/// charge (docs/api.md, "Left for a decision").
pub(super) fn maybe_trigger_auto_refill(
    state: &AppState,
    account: &Account,
    user_id: UserId,
    balance: i64,
) {
    let Some(auto_refill) = &account.auto_refill else {
        return;
    };
    if !auto_refill.enabled || balance >= auto_refill.trigger_below_cents {
        return;
    }
    let state = state.clone();
    tokio::spawn(async move {
        if !state.refills_in_flight.lock().await.insert(user_id) {
            tracing::debug!(user_id = %user_id, "Auto-refill already in flight");
            return;
        }
        if let Err(e) = trigger_auto_refill(&state, user_id).await {
            tracing::warn!(user_id = %user_id, error = %e, "Failed to trigger auto-refill");
        }
        state.refills_in_flight.lock().await.remove(&user_id);
    });
}

/// Charge the customer's saved card for their refill amount and credit it.
///
/// Re-reads the account first: a refill that finished meanwhile, or
/// settings turned off, means there is nothing to do.
async fn trigger_auto_refill(state: &AppState, user_id: UserId) -> Result<(), String> {
    let stripe = state.stripe.as_ref().ok_or("Stripe not configured")?;
    let account = state
        .store
        .get_account(&user_id)
        .await
        .map_err(|e| format!("Failed to get account: {e}"))?
        .ok_or("Account not found")?;
    let Some(settings) = account.auto_refill.filter(|r| r.enabled) else {
        return Ok(());
    };
    if account.balance_cents >= settings.trigger_below_cents {
        return Ok(());
    }
    let customer_id = account
        .stripe_customer_id
        .ok_or("No Stripe customer ID linked to account")?;
    let amount_cents = settings.refill_amount_cents;
    tracing::info!(user_id = %user_id, customer_id = %customer_id, amount_cents = %amount_cents, "Triggering auto-refill");

    // The customer must have a default payment method set up.
    let payment = stripe
        .create_auto_refill_payment(&customer_id, amount_cents)
        .await
        .map_err(|e| format!("Failed to create payment: {e}"))?;
    if payment.status != "succeeded" {
        // A payment that needs the customer (3DS, say) can't complete here.
        return Err(format!(
            "Payment {} requires additional action (status: {})",
            payment.id, payment.status
        ));
    }
    let tx = CreditTransaction::auto_refill(user_id, amount_cents, 0);
    let balance = state
        .store
        .add_credits(&tx)
        .await
        .map_err(|e| format!("Payment {} succeeded but crediting failed: {e}", payment.id))?;
    state.broadcast_balance(&user_id, balance);
    tracing::info!(user_id = %user_id, amount_cents = %amount_cents, new_balance = %balance, transaction_id = %tx.id, payment_id = %payment.id, "Auto-refill completed successfully");
    Ok(())
}
