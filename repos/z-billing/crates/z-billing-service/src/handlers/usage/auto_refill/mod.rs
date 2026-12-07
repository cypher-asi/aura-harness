//! Auto-refill: when a charge leaves the balance below the account's
//! trigger, charge the saved card for the refill amount and credit it.
//!
//! # Guarantees
//!
//! - **One charge per refill, across instances.** The refill is claimed
//!   in the database under the account's row lock
//!   ([`z_billing_store::Store::claim_auto_refill`]) before the card is
//!   charged; a caller without the claim does nothing.
//! - **A retry never charges twice.** The charge carries the refill's
//!   Stripe `Idempotency-Key`. When the outcome is unknown (no answer, a
//!   5xx, a 409), the request is retried once with the same key, and the
//!   refill keeps its key for the next attempt, so Stripe replays its
//!   first answer instead of charging again.
//! - **One credit per refill.** Finishing the claim credits a paid refill
//!   once, in the same transaction that moves the account to its next
//!   refill number.
//!
//! `AppState::refills_in_flight` only spares the database a burst of
//! claims from one instance; the claim is the guarantee.
//!
//! # Failure modes
//!
//! A crashed instance leaves its claim, which another can take after
//! `AUTO_REFILL_CLAIM_TTL` with the same key. A charge whose outcome is
//! unknown is credited when the next attempt (on the next low-balance
//! charge) gets Stripe's replay; Stripe keeps keys for 24 hours, so a
//! charge that went through and isn't retried in that time stays in
//! Stripe uncredited.

use std::time::Duration;

use chrono::Utc;
use z_billing_core::{Account, CreditTransaction, UserId};
use z_billing_store::{RefillClaim, RefillOutcome};

use crate::state::AppState;
use crate::stripe::{PaymentIntent, StripeClient, StripeError};

#[cfg(test)]
mod tests;

/// How long to wait before retrying a charge whose outcome is unknown.
const RETRY_DELAY: Duration = Duration::from_millis(500);

/// Start an auto-refill in the background when the charge left the
/// balance below the account's trigger.
pub(in crate::handlers::usage) fn maybe_trigger_auto_refill(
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
    tokio::spawn(async move { refill(&state, user_id).await });
}

/// Run `user_id`'s refill, unless this instance already runs one.
async fn refill(state: &AppState, user_id: UserId) {
    if !state.refills_in_flight.lock().await.insert(user_id) {
        tracing::debug!(user_id = %user_id, "Auto-refill already in flight here");
        return;
    }
    if let Err(e) = claim_and_charge(state, user_id).await {
        tracing::warn!(user_id = %user_id, error = %e, "Auto-refill failed");
    }
    state.refills_in_flight.lock().await.remove(&user_id);
}

/// Claim the refill, charge it and finish the claim with the outcome.
async fn claim_and_charge(state: &AppState, user_id: UserId) -> Result<(), String> {
    let stripe = state.stripe.as_ref().ok_or("Stripe not configured")?;
    let claim = state
        .store
        .claim_auto_refill(&user_id, Utc::now())
        .await
        .map_err(|e| format!("Failed to claim the refill: {e}"))?;
    let Some(claim) = claim else {
        tracing::debug!(user_id = %user_id, "No auto-refill due, or another instance holds it");
        return Ok(());
    };
    tracing::info!(user_id = %user_id, seq = %claim.seq, amount_cents = %claim.amount_cents, "Triggering auto-refill");
    let outcome = charge(stripe, &claim).await;
    let credited = state
        .store
        .finish_auto_refill(&claim, &outcome)
        .await
        .map_err(|e| {
            format!(
                "Refill {} ended {outcome:?} but finishing it failed: {e}",
                claim.seq
            )
        })?;
    match credited {
        Some(balance) => {
            state.broadcast_balance(&user_id, balance);
            tracing::info!(user_id = %user_id, seq = %claim.seq, new_balance = %balance, "Auto-refill credited");
        }
        None if matches!(outcome, RefillOutcome::Paid(_)) => {
            tracing::info!(user_id = %user_id, seq = %claim.seq, "Auto-refill was already credited");
        }
        None => {}
    }
    Ok(())
}

/// Charge the claim's card with its idempotency key, retrying once (same
/// key) when the first answer leaves the outcome unknown.
async fn charge(stripe: &StripeClient, claim: &RefillClaim) -> RefillOutcome {
    let key = claim.idempotency_key();
    let customer = &claim.stripe_customer_id;
    let mut result = stripe
        .create_auto_refill_payment(customer, claim.amount_cents, &key)
        .await;
    if let Err(e) = &result {
        if e.may_have_charged() {
            tracing::warn!(user_id = %claim.user_id, seq = %claim.seq, error = %e, "Auto-refill charge outcome unknown; retrying with the same key");
            tokio::time::sleep(RETRY_DELAY).await;
            result = stripe
                .create_auto_refill_payment(customer, claim.amount_cents, &key)
                .await;
        }
    }
    outcome_of(claim, result)
}

/// What Stripe's answer means for the refill.
fn outcome_of(claim: &RefillClaim, result: Result<PaymentIntent, StripeError>) -> RefillOutcome {
    match result {
        Ok(payment) if payment.status == "succeeded" => {
            let mut tx = CreditTransaction::auto_refill(claim.user_id, claim.amount_cents, 0);
            tx.metadata = serde_json::json!({
                "payment_intent_id": payment.id,
                "idempotency_key": claim.idempotency_key(),
            });
            RefillOutcome::Paid(tx)
        }
        Ok(payment) if payment.status == "processing" => {
            tracing::warn!(user_id = %claim.user_id, payment_id = %payment.id, "Auto-refill payment still processing");
            RefillOutcome::Unknown
        }
        Ok(payment) => {
            // A payment that needs the customer (3DS, say) can't complete here.
            tracing::warn!(user_id = %claim.user_id, payment_id = %payment.id, status = %payment.status, "Auto-refill payment needs the customer");
            RefillOutcome::Declined
        }
        Err(e) if e.may_have_charged() => {
            tracing::warn!(user_id = %claim.user_id, seq = %claim.seq, error = %e, "Auto-refill charge outcome unknown");
            RefillOutcome::Unknown
        }
        Err(e) => {
            tracing::warn!(user_id = %claim.user_id, seq = %claim.seq, error = %e, "Auto-refill charge declined");
            RefillOutcome::Declined
        }
    }
}
