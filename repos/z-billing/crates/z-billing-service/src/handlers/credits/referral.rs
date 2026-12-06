//! Referral credit grants.

use crate::error::ApiError;
use crate::state::AppState;
use axum::extract::State;
use axum::Json;
use serde::Deserialize;
use std::sync::Arc;
use z_billing_core::CreditTransaction;

// ============================================================================
// Referral Grant
// ============================================================================

/// Referral grant amount — flat 5,000 credits for both inviter and invitee.
#[must_use]
pub fn referral_grant_amount() -> i64 {
    std::env::var("REFERRAL_GRANT_CREDITS")
        .ok()
        .and_then(|v| v.parse().ok())
        .unwrap_or(5000)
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
/// returns `granted: false`. Both grants happen in sequence — invitee
/// is checked first to prevent duplicate grants.
///
/// Both parties receive a flat 5,000 credits ($50) regardless of tier.
///
/// Requires service-to-service auth via `X-API-Key` header.
#[allow(
    clippy::similar_names,
    reason = "inviter and invitee are the referral's own names"
)]
pub async fn referral_grant(
    State(state): State<Arc<AppState>>,
    _auth: crate::auth::ServiceAuth,
    Json(body): Json<ReferralGrantRequest>,
) -> Result<Json<serde_json::Value>, ApiError> {
    let inviter_id: z_billing_core::UserId = body
        .inviter_user_id
        .parse()
        .map_err(|_| ApiError::BadRequest("Invalid inviter user ID".into()))?;
    let invitee_id: z_billing_core::UserId = body
        .invitee_user_id
        .parse()
        .map_err(|_| ApiError::BadRequest("Invalid invitee user ID".into()))?;

    if inviter_id == invitee_id {
        return Err(ApiError::BadRequest(
            "Inviter and invitee cannot be the same user".into(),
        ));
    }

    // Get or create invitee account
    let invitee_account = if let Some(a) = state.store.get_account(&invitee_id)? {
        a
    } else {
        let new_account = z_billing_core::Account::new(invitee_id);
        state.store.put_account(&new_account)?;
        new_account
    };

    // Check if invitee already received a referral bonus
    let already_granted = state.store.has_referral_bonus(&invitee_id)?;

    if already_granted {
        return Ok(Json(serde_json::json!({
            "granted": false,
            "reason": "already_granted",
        })));
    }

    let invitee_amount = referral_grant_amount();

    // Grant to invitee
    let invitee_new_balance = invitee_account.balance_cents + invitee_amount;
    let invitee_tx = CreditTransaction::referral_bonus(
        invitee_id,
        invitee_amount,
        invitee_new_balance,
        format!("Referral bonus — invited by {}", body.inviter_user_id),
    );
    let invitee_balance = state
        .store
        .add_credits(&invitee_id, invitee_amount, &invitee_tx)?;

    // Broadcast invitee balance update
    #[allow(clippy::cast_precision_loss)]
    let _ = state.balance_tx.send(
        serde_json::json!({
            "type": "balance.updated",
            "userId": invitee_id.to_string(),
            "balanceCents": invitee_balance,
            "balanceFormatted": format!("${:.2}", invitee_balance as f64 / 100.0),
        })
        .to_string(),
    );

    // Get or create inviter account and determine bonus amount
    let inviter_account = if let Some(a) = state.store.get_account(&inviter_id)? {
        a
    } else {
        let new_account = z_billing_core::Account::new(inviter_id);
        state.store.put_account(&new_account)?;
        new_account
    };

    let inviter_amount = referral_grant_amount();

    // Grant to inviter
    let inviter_new_balance = inviter_account.balance_cents + inviter_amount;
    let inviter_tx = CreditTransaction::referral_bonus(
        inviter_id,
        inviter_amount,
        inviter_new_balance,
        format!(
            "Referral bonus — {} signed up with your invite",
            body.invitee_user_id
        ),
    );
    let inviter_balance = state
        .store
        .add_credits(&inviter_id, inviter_amount, &inviter_tx)?;

    // Broadcast inviter balance update
    #[allow(clippy::cast_precision_loss)]
    let _ = state.balance_tx.send(
        serde_json::json!({
            "type": "balance.updated",
            "userId": inviter_id.to_string(),
            "balanceCents": inviter_balance,
            "balanceFormatted": format!("${:.2}", inviter_balance as f64 / 100.0),
        })
        .to_string(),
    );

    tracing::info!(
        inviter_id = %inviter_id,
        invitee_id = %invitee_id,
        invitee_amount = %invitee_amount,
        inviter_amount = %inviter_amount,
        "Referral credit grant issued to both parties"
    );

    Ok(Json(serde_json::json!({
        "granted": true,
        "invitee_amount_cents": invitee_amount,
        "inviter_amount_cents": inviter_amount,
        "invitee_balance_cents": invitee_balance,
        "inviter_balance_cents": inviter_balance,
    })))
}
