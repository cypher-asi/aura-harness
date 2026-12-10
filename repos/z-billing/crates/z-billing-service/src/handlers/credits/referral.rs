//! Referral credit grants.
//!
//! The referral record is the invitee's `referred_by`, written once, when
//! its signup grant is issued. A grant pays the invitee once ever
//! (`ReferralOnce`) and the inviter only while it holds fewer than
//! [`referral_inviter_cap`] referral bonuses (`ReferralsBelow`), both
//! checked under the account's lock.

use std::sync::Arc;

use axum::extract::State;
use axum::Json;
use serde::Deserialize;
use z_billing_core::{Account, CreditTransaction, UserId};
use z_billing_store::{CreditGuard, CreditRequest};

use super::grants::{env_amount, parse_user_id};
use crate::config::ServiceScope;
use crate::error::ApiError;
use crate::state::AppState;

/// Referral grant amount (`REFERRAL_GRANT_CREDITS`, default 5,000 credits)
/// for both inviter and invitee.
#[must_use]
pub fn referral_grant_amount() -> i64 {
    env_amount("REFERRAL_GRANT_CREDITS", 5000)
}

/// The most referral bonuses one account may receive
/// (`REFERRAL_INVITER_CAP`, default 20), its own invitee bonus included.
#[must_use]
pub fn referral_inviter_cap() -> i64 {
    env_amount("REFERRAL_INVITER_CAP", 20)
}

/// The balances after a referral grant went through.
#[derive(Debug, Clone, Copy)]
pub struct ReferralBalances {
    /// The amount the invitee got.
    pub amount_cents: i64,
    /// The invitee's balance after the grant.
    pub invitee_balance_cents: i64,
    /// The amount the inviter got: `amount_cents`, or 0 at its cap.
    pub inviter_amount_cents: i64,
    /// The inviter's balance after the grant.
    pub inviter_balance_cents: i64,
}

/// Grant the referral bonus to the invitee, once ever, and then to the
/// inviter, unless the inviter is at its cap. Returns `None` when the
/// invitee already had a referral bonus (or the amount is configured to
/// zero); nothing is granted then.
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
    state.broadcast_balance(invitee_id, invitee_balance);
    let inviter_tx = CreditTransaction::referral_bonus(*inviter_id, amount, 0, inviter_description);
    let (inviter_amount, inviter_balance) = credit_inviter(state, inviter_tx).await?;
    tracing::info!(invitee_id = %invitee_id, inviter_id = %inviter_id, amount_cents = %amount, inviter_amount_cents = %inviter_amount, "Referral credit grant issued");
    Ok(Some(ReferralBalances {
        amount_cents: amount,
        invitee_balance_cents: invitee_balance,
        inviter_amount_cents: inviter_amount,
        inviter_balance_cents: inviter_balance,
    }))
}

/// Credit the inviter's bonus under its cap. Returns the amount credited
/// (0 at the cap) and the inviter's balance.
async fn credit_inviter(
    state: &AppState,
    inviter_tx: CreditTransaction,
) -> Result<(i64, i64), ApiError> {
    let inviter_id = inviter_tx.user_id;
    let amount = inviter_tx.amount_cents;
    let cap = CreditGuard::ReferralsBelow {
        max: referral_inviter_cap(),
    };
    if let Some(balance) = state
        .store
        .credit(&CreditRequest::guarded(inviter_tx, cap))
        .await?
    {
        state.broadcast_balance(&inviter_id, balance);
        return Ok((amount, balance));
    }
    tracing::warn!(inviter_id = %inviter_id, cap = ?cap, "Inviter at its referral cap; not credited");
    let balance = state
        .store
        .get_or_create_account(&inviter_id)
        .await?
        .balance_cents;
    Ok((0, balance))
}

/// Request body for the referral grant endpoint.
#[derive(Debug, Deserialize)]
pub struct ReferralGrantRequest {
    /// The user ID of the person who shared the invite code.
    pub inviter_user_id: String,
    /// The user ID of the new user who signed up with the code.
    pub invitee_user_id: String,
}

/// Why the invitee's record doesn't back a referral by `inviter_id`, as
/// the response's `reason`; `None` when it does.
fn refusal(invitee: &Account, inviter_id: &UserId) -> Option<&'static str> {
    if invitee.signup_grant_at.is_none() {
        return Some("invitee_not_signed_up");
    }
    let referred_by = invitee
        .referred_by
        .as_deref()
        .and_then(|s| s.parse::<UserId>().ok());
    (referred_by != Some(*inviter_id)).then_some("not_referred_by_inviter")
}

/// Grant referral credits to both inviter and invitee.
///
/// The invitee's account must exist and have been referred by the inviter
/// at its signup grant (`referred_by`); otherwise `granted: false` with
/// the reason. Idempotent: an invitee who already received a referral
/// bonus gives `granted: false` (`already_granted`). Requires a service
/// key with the `grants` scope.
#[allow(
    clippy::similar_names,
    reason = "inviter and invitee are the referral's own names"
)]
pub async fn referral_grant(
    State(state): State<Arc<AppState>>,
    auth: crate::auth::ServiceAuth,
    Json(body): Json<ReferralGrantRequest>,
) -> Result<Json<serde_json::Value>, ApiError> {
    auth.require(ServiceScope::Grants)?;
    let inviter_id = parse_user_id(&body.inviter_user_id, "inviter user ID")?;
    let invitee_id = parse_user_id(&body.invitee_user_id, "invitee user ID")?;
    if inviter_id == invitee_id {
        return Err(ApiError::BadRequest(
            "Inviter and invitee cannot be the same user".into(),
        ));
    }
    let invitee = state
        .store
        .get_account(&invitee_id)
        .await?
        .ok_or_else(|| ApiError::NotFound("Invitee account not found".into()))?;
    if let Some(reason) = refusal(&invitee, &inviter_id) {
        tracing::warn!(service = %auth.service_name, invitee_id = %invitee_id, inviter_id = %inviter_id, reason, "Referral grant refused");
        return Ok(Json(
            serde_json::json!({ "granted": false, "reason": reason }),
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
        "inviter_amount_cents": granted.inviter_amount_cents,
        "invitee_balance_cents": granted.invitee_balance_cents,
        "inviter_balance_cents": granted.inviter_balance_cents,
    })))
}
