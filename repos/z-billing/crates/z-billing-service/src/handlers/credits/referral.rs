//! Referral credit grants.

use std::sync::Arc;

use axum::extract::State;
use axum::Json;
use serde::Deserialize;
use z_billing_core::{CreditTransaction, UserId};
use z_billing_store::{CreditGuard, CreditRequest};

use super::grants::{env_amount, parse_user_id};
use crate::error::ApiError;
use crate::state::AppState;

/// Referral grant amount (`REFERRAL_GRANT_CREDITS`, default 5,000 credits)
/// for both inviter and invitee.
#[must_use]
pub fn referral_grant_amount() -> i64 {
    env_amount("REFERRAL_GRANT_CREDITS", 5000)
}

/// The balances after a referral grant went through.
#[derive(Debug, Clone, Copy)]
pub struct ReferralBalances {
    /// The amount each side got.
    pub amount_cents: i64,
    /// The invitee's balance after the grant.
    pub invitee_balance_cents: i64,
    /// The inviter's balance after the grant.
    pub inviter_balance_cents: i64,
}

/// Grant the referral bonus to the invitee, once ever, and then to the
/// inviter. Returns `None` when the invitee already had a referral bonus
/// (or the amount is configured to zero); nothing is granted then.
///
/// The invitee's credit is guarded (`ReferralOnce`) under its account
/// lock, so concurrent calls (an API retry, Stripe's paired subscription
/// events) pay out once; the inviter is credited only after it.
#[allow(
    clippy::similar_names,
    reason = "inviter and invitee are the referral's own names"
)]
pub async fn grant_referral(
    state: &AppState,
    invitee_id: &UserId,
    inviter_id: &UserId,
    inviter_description: String,
) -> Result<Option<ReferralBalances>, ApiError> {
    let amount = referral_grant_amount();
    if amount <= 0 {
        return Ok(None);
    }
    state.store.get_or_create_account(invitee_id).await?;
    state.store.get_or_create_account(inviter_id).await?;
    let invitee_tx = CreditTransaction::referral_bonus(
        *invitee_id,
        amount,
        0,
        format!("Referral bonus — invited by {inviter_id}"),
    );
    let request = CreditRequest::guarded(invitee_tx, CreditGuard::ReferralOnce);
    let Some(invitee_balance) = state.store.credit(&request).await? else {
        return Ok(None);
    };
    let inviter_tx = CreditTransaction::referral_bonus(*inviter_id, amount, 0, inviter_description);
    let inviter_balance = state.store.add_credits(&inviter_tx).await?;
    state.broadcast_balance(invitee_id, invitee_balance);
    state.broadcast_balance(inviter_id, inviter_balance);
    tracing::info!(invitee_id = %invitee_id, inviter_id = %inviter_id, amount_cents = %amount, "Referral credit grant issued to both parties");
    Ok(Some(ReferralBalances {
        amount_cents: amount,
        invitee_balance_cents: invitee_balance,
        inviter_balance_cents: inviter_balance,
    }))
}

/// Request body for the referral grant endpoint.
#[derive(Debug, Deserialize)]
pub struct ReferralGrantRequest {
    /// The user ID of the person who shared the invite code.
    pub inviter_user_id: String,
    /// The user ID of the new user who signed up with the code.
    pub invitee_user_id: String,
}

/// Grant referral credits to both inviter and invitee.
///
/// Idempotent: if this invitee has already received a referral bonus,
/// returns `granted: false`. Requires service auth (`X-API-Key`).
#[allow(
    clippy::similar_names,
    reason = "inviter and invitee are the referral's own names"
)]
pub async fn referral_grant(
    State(state): State<Arc<AppState>>,
    _auth: crate::auth::ServiceAuth,
    Json(body): Json<ReferralGrantRequest>,
) -> Result<Json<serde_json::Value>, ApiError> {
    let inviter_id = parse_user_id(&body.inviter_user_id, "inviter user ID")?;
    let invitee_id = parse_user_id(&body.invitee_user_id, "invitee user ID")?;
    if inviter_id == invitee_id {
        return Err(ApiError::BadRequest(
            "Inviter and invitee cannot be the same user".into(),
        ));
    }
    let description = format!("Referral bonus — {invitee_id} signed up with your invite");
    let Some(granted) = grant_referral(&state, &invitee_id, &inviter_id, description).await? else {
        return Ok(Json(serde_json::json!({
            "granted": false,
            "reason": "already_granted",
        })));
    };
    Ok(Json(serde_json::json!({
        "granted": true,
        "invitee_amount_cents": granted.amount_cents,
        "inviter_amount_cents": granted.amount_cents,
        "invitee_balance_cents": granted.invitee_balance_cents,
        "inviter_balance_cents": granted.inviter_balance_cents,
    })))
}
