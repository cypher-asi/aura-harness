//! A signed-in user's subscription changed in z-billing: `POST
//! /v1/billing/subscription/checkout`, `/portal` and `/cancel`.
//!
//! As the reads do, each route checks the caller's JWT, then forwards the
//! same bearer token to z-billing and passes its status and JSON body back
//! unchanged, so z-billing decides what a user may change.
//!
//! - Nothing here charges money. Checkout and the portal answer a Stripe
//!   URL the user opens and confirms in; cancelling sets the subscription
//!   to end with its period.
//! - Checkout's body is built here from a plan this module knows
//!   ([`PAID_PLANS`]); any other plan is `400` without a call to
//!   z-billing, and nothing else the caller sent is passed on.

use axum::extract::State;
use axum::http::{HeaderMap, Method};
use axum::response::Response;
use axum::Json;
use serde::Deserialize;
use serde_json::json;

use aura_gateway_auth::AuthUser;
use aura_gateway_core::AppError;

use super::send;
use crate::state::AppState;

/// The plans z-billing sells through Stripe Checkout.
pub const PAID_PLANS: [&str; 3] = ["pro", "crusader", "sage"];

/// What `POST /v1/billing/subscription/checkout` takes.
#[derive(Debug, Deserialize)]
pub struct CheckoutRequest {
    plan: String,
}

/// `POST /v1/billing/subscription/checkout {"plan"}`: a Stripe Checkout
/// URL for a paid plan (z-billing `POST /v1/subscriptions/checkout`).
pub async fn checkout(
    _auth: AuthUser,
    State(state): State<AppState>,
    headers: HeaderMap,
    Json(request): Json<CheckoutRequest>,
) -> Result<Response, AppError> {
    let plan = PAID_PLANS
        .iter()
        .find(|known| **known == request.plan)
        .ok_or_else(|| {
            AppError::BadRequest(format!(
                "Unknown plan '{}': it must be pro, crusader or sage",
                request.plan
            ))
        })?;
    let body = json!({ "plan": plan });
    send(
        &state,
        &headers,
        Method::POST,
        "/v1/subscriptions/checkout",
        Some(body),
    )
    .await
}

/// `POST /v1/billing/subscription/portal`: a Stripe Customer Portal URL,
/// where a subscriber changes plans or the card (z-billing `POST
/// /v1/subscriptions/portal`).
pub async fn portal(
    _auth: AuthUser,
    State(state): State<AppState>,
    headers: HeaderMap,
) -> Result<Response, AppError> {
    send(
        &state,
        &headers,
        Method::POST,
        "/v1/subscriptions/portal",
        None,
    )
    .await
}

/// `POST /v1/billing/subscription/cancel`: cancel the subscription at the
/// end of its period (z-billing `POST /api/subscriptions/cancel`).
pub async fn cancel(
    _auth: AuthUser,
    State(state): State<AppState>,
    headers: HeaderMap,
) -> Result<Response, AppError> {
    send(
        &state,
        &headers,
        Method::POST,
        "/api/subscriptions/cancel",
        None,
    )
    .await
}
