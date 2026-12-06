//! Webhook handlers for Stripe and Lago.

use std::sync::Arc;

use axum::extract::State;
use axum::http::HeaderMap;
use axum::Json;
use serde::{Deserialize, Serialize};

use crate::crypto::{constant_time_eq, hmac_sha256_hex};
use crate::error::ApiError;
use crate::state::AppState;

mod lago_events;
mod stripe_checkout;
mod stripe_subscriptions;
use lago_events::{
    handle_lago_invoice_created, handle_lago_subscription_started,
    handle_lago_subscription_terminated, handle_lago_usage_threshold,
};
use stripe_checkout::{
    extract_user_id, handle_checkout_completed, handle_payment_succeeded, plan_from_invoice_lines,
    plan_from_stripe_price_id,
};
use stripe_subscriptions::{
    handle_invoice_paid, handle_payment_failed, handle_subscription_deleted,
    handle_subscription_update,
};

/// Stripe webhook payload (simplified).
#[derive(Debug, Deserialize)]
pub struct StripeWebhook {
    /// Event type.
    #[serde(rename = "type")]
    pub event_type: String,
    /// Event ID.
    pub id: String,
    /// Event data.
    pub data: StripeEventData,
}

/// Stripe event data container.
#[derive(Debug, Deserialize)]
pub struct StripeEventData {
    /// Event object.
    pub object: serde_json::Value,
}

/// Webhook response.
#[derive(Debug, Serialize)]
pub struct WebhookResponse {
    /// Whether the webhook was processed.
    pub received: bool,
}

/// Handle Stripe webhooks.
pub async fn stripe_webhook(
    State(state): State<Arc<AppState>>,
    headers: HeaderMap,
    body: String,
) -> Result<Json<WebhookResponse>, ApiError> {
    // Get signature header (required even if we skip verification)
    let signature = headers
        .get("stripe-signature")
        .and_then(|v| v.to_str().ok());

    // Verify signature -- reject if webhook secret or client is not configured
    let stripe = state.stripe.as_ref().ok_or_else(|| {
        tracing::error!("Stripe webhook received but Stripe client not configured");
        ApiError::Internal("Webhook processing unavailable".into())
    })?;

    if state.config.stripe_webhook_secret.is_none() {
        tracing::error!("Stripe webhook received but STRIPE_WEBHOOK_SECRET not configured");
        return Err(ApiError::Internal("Webhook processing unavailable".into()));
    }

    let sig = signature.ok_or_else(|| ApiError::BadRequest("Missing Stripe signature".into()))?;

    stripe.verify_webhook_signature(&body, sig).map_err(|e| {
        tracing::warn!(error = %e, "Invalid Stripe webhook signature");
        ApiError::BadRequest("Invalid webhook signature".into())
    })?;

    // Parse webhook payload
    let webhook: StripeWebhook =
        serde_json::from_str(&body).map_err(|e| ApiError::BadRequest(e.to_string()))?;

    tracing::info!(
        event_type = %webhook.event_type,
        event_id = %webhook.id,
        "Received Stripe webhook"
    );

    // Replay protection: reject if this event was already processed
    if state.store.has_webhook_event(&webhook.id)? {
        tracing::warn!(event_id = %webhook.id, "Duplicate Stripe webhook event, skipping");
        return Ok(Json(WebhookResponse { received: true }));
    }

    // Handle different event types
    let event_type = webhook.event_type.as_str();
    match event_type {
        "checkout.session.completed" => {
            handle_checkout_completed(&state, &webhook.data.object).await?;
        }
        "payment_intent.succeeded" => {
            handle_payment_succeeded(&state, &webhook.data.object).await?;
        }
        "customer.subscription.created" | "customer.subscription.updated" => {
            handle_subscription_update(&state, &webhook.data.object, event_type).await?;
        }
        "customer.subscription.deleted" => {
            handle_subscription_deleted(&state, &webhook.data.object).await?;
        }
        "invoice.paid" => {
            handle_invoice_paid(&state, &webhook.data.object).await?;
        }
        "invoice.payment_failed" => {
            handle_payment_failed(&state, &webhook.data.object).await?;
        }
        _ => {
            tracing::debug!(event_type = %webhook.event_type, "Unhandled Stripe event");
        }
    }

    // Record event as processed for replay protection
    state.store.record_webhook_event(&webhook.id, "stripe")?;

    Ok(Json(WebhookResponse { received: true }))
}

/// Lago webhook payload.
#[derive(Debug, Deserialize)]
pub struct LagoWebhook {
    /// Webhook type.
    pub webhook_type: String,
    /// Object type.
    pub object_type: String,
    /// Event data.
    #[serde(flatten)]
    pub data: serde_json::Value,
}

/// Handle Lago webhooks.
pub async fn lago_webhook(
    State(state): State<Arc<AppState>>,
    headers: HeaderMap,
    body: String,
) -> Result<Json<WebhookResponse>, ApiError> {
    // Verify webhook signature -- reject if secret is not configured
    let webhook_secret = state.config.lago_webhook_secret.as_ref().ok_or_else(|| {
        tracing::error!("Lago webhook received but LAGO_WEBHOOK_SECRET not configured");
        ApiError::Internal("Webhook processing unavailable".into())
    })?;

    let signature = headers
        .get("x-lago-signature")
        .and_then(|v| v.to_str().ok())
        .ok_or_else(|| ApiError::BadRequest("Missing Lago signature".into()))?;

    verify_lago_signature(&body, signature, webhook_secret).map_err(|e| {
        tracing::warn!(error = %e, "Invalid Lago webhook signature");
        ApiError::BadRequest("Invalid webhook signature".into())
    })?;

    // Parse webhook payload
    let webhook: LagoWebhook =
        serde_json::from_str(&body).map_err(|e| ApiError::BadRequest(e.to_string()))?;

    tracing::info!(
        webhook_type = %webhook.webhook_type,
        object_type = %webhook.object_type,
        "Received Lago webhook"
    );

    // Build dedup key from webhook_type + inner lago_id (Lago has no top-level event ID)
    let lago_id = webhook
        .data
        .get(&webhook.object_type)
        .or_else(|| webhook.data.get("subscription"))
        .or_else(|| webhook.data.get("invoice"))
        .and_then(|obj| obj.get("lago_id"))
        .and_then(|v| v.as_str())
        .unwrap_or("unknown");
    let dedup_key = format!("lago:{}:{}", webhook.webhook_type, lago_id);

    // Replay protection: reject if this event was already processed
    if state.store.has_webhook_event(&dedup_key)? {
        tracing::warn!(dedup_key = %dedup_key, "Duplicate Lago webhook event, skipping");
        return Ok(Json(WebhookResponse { received: true }));
    }

    // Handle different webhook types
    match webhook.webhook_type.as_str() {
        "subscription.started" => {
            handle_lago_subscription_started(&state, &webhook.data).await?;
        }
        "subscription.terminated" => {
            handle_lago_subscription_terminated(&state, &webhook.data).await?;
        }
        "invoice.created" => {
            handle_lago_invoice_created(&state, &webhook.data).await?;
        }
        "subscription.usage_threshold_reached" => {
            handle_lago_usage_threshold(&state, &webhook.data).await?;
        }
        _ => {
            tracing::debug!(webhook_type = %webhook.webhook_type, "Unhandled Lago event");
        }
    }

    // Record event as processed for replay protection
    state.store.record_webhook_event(&dedup_key, "lago")?;

    Ok(Json(WebhookResponse { received: true }))
}

// ============================================================================
// Signature Verification Helpers
// ============================================================================

/// Verify Lago webhook signature using HMAC-SHA256.
///
/// Lago signs webhooks with HMAC-SHA256 using the webhook secret.
/// The signature header contains the hex-encoded signature.
fn verify_lago_signature(body: &str, signature: &str, secret: &str) -> Result<(), String> {
    let expected = hmac_sha256_hex(secret, body);

    // Use constant-time comparison to prevent timing attacks
    if constant_time_eq(&expected, signature) {
        Ok(())
    } else {
        Err("Signature mismatch".into())
    }
}

/// Sync subscription pro status to zos-api.
///
/// Calls zos-api's internal billing endpoint to update the user's
/// `isZeroPro` flag. Any paid tier (Pro/Crusader/Sage) sets it to true,
/// Mortal (or no subscription) sets it to false.
///
/// Fire-and-forget: logs errors but does not fail the webhook handler.
fn sync_pro_status_to_zos(state: &AppState, user_id: &z_billing_core::UserId, is_pro: bool) {
    let zos_url = match &state.config.zos_api_url {
        Some(url) => url.clone(),
        None => return, // Not configured, skip silently
    };
    let zos_token = match &state.config.zos_api_internal_token {
        Some(token) => token.clone(),
        None => return,
    };

    let url = format!("{zos_url}/internal/billing/pro-status-changed");
    let user_id_str = user_id.to_string();

    tokio::spawn(async move {
        let client = reqwest::Client::new();
        match client
            .post(&url)
            .header("x-internal-token", &zos_token)
            .json(&serde_json::json!({
                "userId": user_id_str,
                "isZeroPro": is_pro,
            }))
            .send()
            .await
        {
            Ok(resp) if resp.status().is_success() => {
                tracing::info!(
                    user_id = %user_id_str,
                    is_pro = %is_pro,
                    "Synced pro status to zos-api"
                );
            }
            Ok(resp) => {
                let status = resp.status();
                let body = resp.text().await.unwrap_or_default();
                tracing::warn!(
                    user_id = %user_id_str,
                    status = %status,
                    body = %body,
                    "Failed to sync pro status to zos-api"
                );
            }
            Err(err) => {
                tracing::warn!(
                    user_id = %user_id_str,
                    error = %err,
                    "Failed to sync pro status to zos-api"
                );
            }
        }
    });
}

#[cfg(test)]
#[allow(
    clippy::cast_precision_loss,
    clippy::cast_possible_truncation,
    clippy::cast_sign_loss
)]
mod tests;
