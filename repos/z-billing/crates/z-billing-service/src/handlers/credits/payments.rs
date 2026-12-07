//! Buying credits through Stripe, payment history and auto-refill settings.

use std::sync::Arc;

use axum::extract::{Query, State};
use axum::Json;
use serde::{Deserialize, Serialize};

use z_billing_core::{
    AutoRefill, DEFAULT_AUTO_REFILL_AMOUNT_CENTS, DEFAULT_AUTO_REFILL_TRIGGER_CENTS,
};

use z_billing_store::StoreError;

use crate::auth::AuthUser;
use crate::error::ApiError;
use crate::state::AppState;
use crate::stripe::PaymentResponse;

/// Minimum credit purchase in cents ($5).
const MIN_PURCHASE_CENTS: i64 = 500;

/// Maximum credit purchase in cents ($1000).
const MAX_PURCHASE_CENTS: i64 = 100_000;

/// Minimum auto-refill trigger threshold in cents ($1).
const MIN_AUTO_REFILL_TRIGGER_CENTS: i64 = 100;

/// Minimum auto-refill amount in cents ($5).
const MIN_AUTO_REFILL_AMOUNT_CENTS: i64 = 500;

/// Purchase credits request.
#[derive(Debug, Deserialize)]
pub struct PurchaseCreditsRequest {
    /// Amount in dollars to purchase.
    pub amount_usd: f64,
}

/// Purchase credits response.
#[derive(Debug, Serialize)]
pub struct PurchaseCreditsResponse {
    /// Stripe checkout session URL.
    pub checkout_url: String,
    /// Session ID for tracking.
    pub session_id: String,
}

/// A purchase amount in dollars as whole cents, within $5 to $1000. NaN
/// and infinities are refused.
fn purchase_cents(amount_usd: f64) -> Result<i64, ApiError> {
    if !amount_usd.is_finite() {
        return Err(ApiError::BadRequest("amount_usd must be a number".into()));
    }
    let min_usd = MIN_PURCHASE_CENTS / 100;
    let max_usd = MAX_PURCHASE_CENTS / 100;
    #[allow(
        clippy::cast_possible_truncation,
        reason = "finite and checked against the bounds just below"
    )]
    let cents = (amount_usd * 100.0).round().clamp(-1.0, 1e12) as i64;
    if cents < MIN_PURCHASE_CENTS {
        return Err(ApiError::BadRequest(format!(
            "Minimum purchase is ${min_usd}"
        )));
    }
    if cents > MAX_PURCHASE_CENTS {
        return Err(ApiError::BadRequest(format!(
            "Maximum purchase is ${max_usd}"
        )));
    }
    Ok(cents)
}

/// Initiate a credit purchase via Stripe Checkout. Credits are 1:1 with
/// the cents paid; they are added when Stripe's
/// `checkout.session.completed` webhook arrives.
pub async fn purchase_credits(
    State(state): State<Arc<AppState>>,
    auth: AuthUser,
    Json(body): Json<PurchaseCreditsRequest>,
) -> Result<Json<PurchaseCreditsResponse>, ApiError> {
    let amount_cents = purchase_cents(body.amount_usd)?;
    let stripe = state
        .stripe
        .as_ref()
        .ok_or_else(|| ApiError::ExternalService("Stripe not configured".into()))?;
    let account = state
        .store
        .get_account(&auth.user_id)
        .await?
        .ok_or_else(|| ApiError::NotFound("Account not found".into()))?;
    tracing::info!(user_id = %auth.user_id, amount_cents = %amount_cents, "Initiating credit purchase");

    let success_url = format!("{}/checkout/success", state.config.frontend_url);
    let cancel_url = format!("{}/checkout/cancelled", state.config.frontend_url);
    let session = stripe
        .create_checkout_session(
            account.stripe_customer_id.as_deref(),
            &auth.user_id.to_string(),
            amount_cents,
            amount_cents,
            &success_url,
            &cancel_url,
        )
        .await
        .map_err(|e| {
            tracing::error!(error = %e, "Failed to create Stripe checkout session");
            ApiError::ExternalService(format!("Failed to create checkout session: {e}"))
        })?;
    let checkout_url = session
        .url
        .ok_or_else(|| ApiError::ExternalService("Stripe returned no checkout URL".into()))?;
    tracing::info!(user_id = %auth.user_id, session_id = %session.id, "Stripe checkout session created");
    Ok(Json(PurchaseCreditsResponse {
        checkout_url,
        session_id: session.id,
    }))
}

/// Auto-refill configuration request.
#[derive(Debug, Deserialize)]
pub struct AutoRefillRequest {
    /// Whether to enable auto-refill.
    pub enabled: bool,
    /// Trigger when balance drops below this (in cents).
    pub trigger_below_cents: Option<i64>,
    /// Amount to refill (in cents).
    pub refill_amount_cents: Option<i64>,
}

impl AutoRefillRequest {
    /// The settings asked for, with defaults, or why they're refused.
    fn settings(&self) -> Result<AutoRefill, ApiError> {
        let trigger = self
            .trigger_below_cents
            .unwrap_or(DEFAULT_AUTO_REFILL_TRIGGER_CENTS);
        if trigger < MIN_AUTO_REFILL_TRIGGER_CENTS {
            return Err(ApiError::BadRequest(format!(
                "Trigger threshold must be at least {MIN_AUTO_REFILL_TRIGGER_CENTS} cents (${})",
                MIN_AUTO_REFILL_TRIGGER_CENTS / 100
            )));
        }
        let amount = self
            .refill_amount_cents
            .unwrap_or(DEFAULT_AUTO_REFILL_AMOUNT_CENTS);
        if !(MIN_AUTO_REFILL_AMOUNT_CENTS..=MAX_PURCHASE_CENTS).contains(&amount) {
            return Err(ApiError::BadRequest(format!(
                "Refill amount must be between {MIN_AUTO_REFILL_AMOUNT_CENTS} and {MAX_PURCHASE_CENTS} cents"
            )));
        }
        Ok(AutoRefill {
            enabled: self.enabled,
            trigger_below_cents: trigger,
            refill_amount_cents: amount,
        })
    }
}

/// Configure auto-refill settings.
pub async fn configure_auto_refill(
    State(state): State<Arc<AppState>>,
    auth: AuthUser,
    Json(body): Json<AutoRefillRequest>,
) -> Result<Json<serde_json::Value>, ApiError> {
    let settings = body.settings()?;
    let account = state
        .store
        .edit_account(&auth.user_id, &|a| a.auto_refill = Some(settings.clone()))
        .await
        .map_err(|e| match e {
            StoreError::NotFound { .. } => ApiError::NotFound("Account not found".into()),
            e => e.into(),
        })?;
    tracing::info!(user_id = %auth.user_id, enabled = %body.enabled, "Auto-refill configured");
    Ok(Json(serde_json::json!({
        "auto_refill": account.auto_refill
    })))
}

/// Payment history query parameters.
#[derive(Debug, Deserialize)]
pub struct ListPaymentsQuery {
    /// Maximum number of payments to return (default: 10, max: 100).
    #[serde(default = "default_payments_limit")]
    pub limit: u32,
}

fn default_payments_limit() -> u32 {
    10
}

/// Payment history response.
#[derive(Debug, Serialize)]
pub struct ListPaymentsResponse {
    /// List of payments.
    pub payments: Vec<PaymentResponse>,
    /// Whether there are more payments.
    pub has_more: bool,
}

/// List payment history from Stripe.
pub async fn list_payments(
    State(state): State<Arc<AppState>>,
    auth: AuthUser,
    Query(query): Query<ListPaymentsQuery>,
) -> Result<Json<ListPaymentsResponse>, ApiError> {
    let stripe = state
        .stripe
        .as_ref()
        .ok_or_else(|| ApiError::ExternalService("Stripe not configured".into()))?;
    let account = state
        .store
        .get_account(&auth.user_id)
        .await?
        .ok_or_else(|| ApiError::NotFound("Account not found".into()))?;
    let customer_id = account
        .stripe_customer_id
        .ok_or_else(|| ApiError::NotFound("No Stripe customer linked to account".into()))?;
    let payment_list = stripe
        .list_payment_intents(&customer_id, Some(query.limit.min(100)))
        .await
        .map_err(|e| {
            tracing::error!(error = %e, "Failed to list payment intents");
            ApiError::ExternalService(format!("Failed to fetch payment history: {e}"))
        })?;
    Ok(Json(ListPaymentsResponse {
        payments: payment_list
            .data
            .iter()
            .map(PaymentResponse::from)
            .collect(),
        has_more: payment_list.has_more,
    }))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn purchase_cents_takes_dollars_in_range() {
        assert_eq!(purchase_cents(5.0).unwrap(), 500);
        assert_eq!(purchase_cents(12.345).unwrap(), 1235);
        assert_eq!(purchase_cents(1000.0).unwrap(), 100_000);
    }

    #[test]
    fn purchase_cents_refuses_out_of_range_and_non_numbers() {
        for amount in [
            4.99,
            1000.01,
            -5.0,
            f64::NAN,
            f64::INFINITY,
            f64::NEG_INFINITY,
            1e300,
        ] {
            assert!(purchase_cents(amount).is_err(), "{amount}");
        }
    }

    #[test]
    fn auto_refill_settings_default_and_validate() {
        let request = AutoRefillRequest {
            enabled: true,
            trigger_below_cents: None,
            refill_amount_cents: None,
        };
        let settings = request.settings().unwrap();
        assert_eq!(
            settings.trigger_below_cents,
            DEFAULT_AUTO_REFILL_TRIGGER_CENTS
        );
        assert_eq!(
            settings.refill_amount_cents,
            DEFAULT_AUTO_REFILL_AMOUNT_CENTS
        );
        for (trigger, amount) in [(Some(99), None), (None, Some(499)), (None, Some(100_001))] {
            let request = AutoRefillRequest {
                enabled: true,
                trigger_below_cents: trigger,
                refill_amount_cents: amount,
            };
            assert!(request.settings().is_err());
        }
    }
}
