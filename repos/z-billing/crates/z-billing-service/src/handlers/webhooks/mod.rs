//! Webhook handlers for Stripe and Lago.
//!
//! Each delivery is verified, then claimed in the store before it is
//! handled: a concurrent or later redelivery of a claimed event is
//! acknowledged without being handled again. A handler that fails
//! releases its claim, so the sender's retry is handled; one that
//! succeeds completes it.

use std::future::Future;
use std::sync::Arc;

use axum::extract::State;
use axum::http::HeaderMap;
use axum::Json;
use serde::{Deserialize, Serialize};

use crate::crypto::{decode_signature, sha256_hex, verify_hmac_sha256};
use crate::error::ApiError;
use crate::state::AppState;

mod lago_events;
mod stripe_checkout;
mod stripe_subscriptions;
mod zos;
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
use zos::sync_pro_status_to_zos;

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
    /// Whether the webhook was received (always `true` on success).
    pub received: bool,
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

/// A string field of a JSON object.
pub(super) fn str_field<'a>(data: &'a serde_json::Value, name: &str) -> Option<&'a str> {
    data.get(name).and_then(serde_json::Value::as_str)
}

/// Run `handle` once per event: claim the event, run it, then complete
/// the claim, or release it when the handler fails.
async fn handle_once<F>(
    state: &AppState,
    event_id: &str,
    source: &str,
    handle: F,
) -> Result<Json<WebhookResponse>, ApiError>
where
    F: Future<Output = Result<(), ApiError>>,
{
    let now = chrono::Utc::now();
    if !state
        .store
        .claim_webhook_event(event_id, source, now)
        .await?
    {
        tracing::info!(event_id = %event_id, source, "Webhook event already handled or in progress, skipping");
        return Ok(Json(WebhookResponse { received: true }));
    }
    if let Err(error) = handle.await {
        if let Err(release) = state.store.release_webhook_event(event_id).await {
            // The claim expires after WEBHOOK_CLAIM_TTL; the retry waits.
            tracing::error!(event_id = %event_id, error = %release, "Failed to release webhook claim");
        }
        return Err(error);
    }
    state.store.complete_webhook_event(event_id).await?;
    Ok(Json(WebhookResponse { received: true }))
}

/// Handle Stripe webhooks.
pub async fn stripe_webhook(
    State(state): State<Arc<AppState>>,
    headers: HeaderMap,
    body: String,
) -> Result<Json<WebhookResponse>, ApiError> {
    verify_stripe(&state, &headers, &body)?;
    let webhook: StripeWebhook =
        serde_json::from_str(&body).map_err(|e| ApiError::BadRequest(e.to_string()))?;
    tracing::info!(event_type = %webhook.event_type, event_id = %webhook.id, "Received Stripe webhook");
    let handler = dispatch_stripe(&state, &webhook);
    handle_once(&state, &webhook.id, "stripe", handler).await
}

/// Check the `Stripe-Signature` header; without a configured Stripe client
/// and webhook secret, every delivery is refused.
fn verify_stripe(state: &AppState, headers: &HeaderMap, body: &str) -> Result<(), ApiError> {
    let stripe = state.stripe.as_ref().ok_or_else(|| {
        tracing::error!("Stripe webhook received but Stripe client not configured");
        ApiError::Internal("Webhook processing unavailable".into())
    })?;
    if state.config.stripe_webhook_secret.is_none() {
        tracing::error!("Stripe webhook received but STRIPE_WEBHOOK_SECRET not configured");
        return Err(ApiError::Internal("Webhook processing unavailable".into()));
    }
    let signature = headers
        .get("stripe-signature")
        .and_then(|v| v.to_str().ok())
        .ok_or_else(|| ApiError::BadRequest("Missing Stripe signature".into()))?;
    let now = chrono::Utc::now().timestamp();
    stripe
        .verify_webhook_signature(body, signature, now)
        .map_err(|e| {
            tracing::warn!(error = %e, "Invalid Stripe webhook signature");
            ApiError::BadRequest("Invalid webhook signature".into())
        })
}

async fn dispatch_stripe(state: &AppState, webhook: &StripeWebhook) -> Result<(), ApiError> {
    let data = &webhook.data.object;
    let event_type = webhook.event_type.as_str();
    match event_type {
        "checkout.session.completed" => handle_checkout_completed(state, data).await,
        "payment_intent.succeeded" => {
            handle_payment_succeeded(data);
            Ok(())
        }
        "customer.subscription.created" | "customer.subscription.updated" => {
            handle_subscription_update(state, data, event_type).await
        }
        "customer.subscription.deleted" => handle_subscription_deleted(state, data).await,
        "invoice.paid" => handle_invoice_paid(state, data).await,
        "invoice.payment_failed" => handle_payment_failed(state, data).await,
        _ => {
            tracing::debug!(event_type = %event_type, "Unhandled Stripe event");
            Ok(())
        }
    }
}

/// Handle Lago webhooks.
pub async fn lago_webhook(
    State(state): State<Arc<AppState>>,
    headers: HeaderMap,
    body: String,
) -> Result<Json<WebhookResponse>, ApiError> {
    verify_lago(&state, &headers, &body)?;
    let webhook: LagoWebhook =
        serde_json::from_str(&body).map_err(|e| ApiError::BadRequest(e.to_string()))?;
    tracing::info!(webhook_type = %webhook.webhook_type, object_type = %webhook.object_type, "Received Lago webhook");
    let dedup_key = lago_dedup_key(&webhook, &body);
    let handler = dispatch_lago(&state, &webhook);
    handle_once(&state, &dedup_key, "lago", handler).await
}

/// Check the `X-Lago-Signature` header: the HMAC-SHA256 of the body under
/// `LAGO_WEBHOOK_SECRET`, in hex or base64.
fn verify_lago(state: &AppState, headers: &HeaderMap, body: &str) -> Result<(), ApiError> {
    let secret = state.config.lago_webhook_secret.as_deref().ok_or_else(|| {
        tracing::error!("Lago webhook received but LAGO_WEBHOOK_SECRET not configured");
        ApiError::Internal("Webhook processing unavailable".into())
    })?;
    let signature = headers
        .get("x-lago-signature")
        .and_then(|v| v.to_str().ok())
        .ok_or_else(|| ApiError::BadRequest("Missing Lago signature".into()))?;
    let valid =
        decode_signature(signature).is_some_and(|mac| verify_hmac_sha256(secret, body, &mac));
    if valid {
        Ok(())
    } else {
        tracing::warn!("Invalid Lago webhook signature");
        Err(ApiError::BadRequest("Invalid webhook signature".into()))
    }
}

/// Lago has no event ID: the key is the webhook type and the object's
/// `lago_id`, else a SHA-256 of the body, so events without an ID are
/// never mistaken for each other.
fn lago_dedup_key(webhook: &LagoWebhook, body: &str) -> String {
    let lago_id = webhook
        .data
        .get(&webhook.object_type)
        .or_else(|| webhook.data.get("subscription"))
        .or_else(|| webhook.data.get("invoice"))
        .and_then(|obj| str_field(obj, "lago_id"));
    match lago_id {
        Some(id) => format!("lago:{}:{id}", webhook.webhook_type),
        None => format!(
            "lago:{}:sha256:{}",
            webhook.webhook_type,
            sha256_hex(body.as_bytes())
        ),
    }
}

async fn dispatch_lago(state: &AppState, webhook: &LagoWebhook) -> Result<(), ApiError> {
    let data = &webhook.data;
    match webhook.webhook_type.as_str() {
        "subscription.started" => handle_lago_subscription_started(state, data).await,
        "subscription.terminated" => {
            handle_lago_subscription_terminated(data);
            Ok(())
        }
        "invoice.created" => {
            handle_lago_invoice_created(data);
            Ok(())
        }
        "subscription.usage_threshold_reached" => {
            handle_lago_usage_threshold(data);
            Ok(())
        }
        other => {
            tracing::debug!(webhook_type = %other, "Unhandled Lago event");
            Ok(())
        }
    }
}

#[cfg(test)]
mod tests;
