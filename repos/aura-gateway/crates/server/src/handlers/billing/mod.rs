//! A signed-in user's own billing, read from z-billing: `GET
//! /v1/billing/account`, `/subscription`, `/transactions` and `/payments`;
//! and the subscription changed there: `POST
//! /v1/billing/subscription/checkout`, `/portal` and `/cancel`
//! ([`actions`]).
//!
//! Each route checks the caller's JWT ([`AuthUser`]), then forwards the
//! same bearer token to z-billing's matching user endpoint and passes its
//! successful JSON body back unchanged. Error bodies are not forwarded.
//! Authorization stays in z-billing,
//! which reads the user from the token; the gateway's service key is not
//! used here, so a caller only ever reads their own account.
//!
//! - Only `limit` and `offset` reach z-billing, as numbers, capped at
//!   [`MAX_LIMIT`] and [`MAX_OFFSET`].
//! - z-billing gets [`UPSTREAM_TIMEOUT`] to answer; unreachable or too
//!   slow is `503 BILLING_UNAVAILABLE`.

pub mod actions;
mod errors;

#[cfg(test)]
mod action_tests;
#[cfg(test)]
mod tests;

use std::time::Duration;

use axum::body::Body;
use axum::extract::{Query, State};
use axum::http::{header, HeaderMap, Method};
use axum::response::Response;
use serde::Deserialize;
use serde_json::Value;

use aura_gateway_auth::AuthUser;
use aura_gateway_core::AppError;

use crate::state::AppState;

/// Do not replay a credentialed billing request at a redirect destination.
/// Other integrations retain their own redirect policies.
pub(crate) fn client() -> reqwest::Result<reqwest::Client> {
    reqwest::Client::builder()
        .redirect(reqwest::redirect::Policy::none())
        .build()
}

/// How long z-billing has to answer a billing read.
const UPSTREAM_TIMEOUT: Duration = Duration::from_secs(10);

/// The most rows a page may ask for (z-billing's own cap).
const MAX_LIMIT: u32 = 100;

/// The furthest a page may start into the history.
const MAX_OFFSET: u32 = 100_000;

/// The paging a list route takes; anything else in the query is dropped.
#[derive(Debug, Default, Deserialize)]
pub struct PageQuery {
    limit: Option<u32>,
    offset: Option<u32>,
}

impl PageQuery {
    /// The query string z-billing gets, capped; empty without paging.
    fn forwarded(&self) -> String {
        let mut parts = Vec::new();
        if let Some(limit) = self.limit {
            parts.push(format!("limit={}", limit.min(MAX_LIMIT)));
        }
        if let Some(offset) = self.offset {
            parts.push(format!("offset={}", offset.min(MAX_OFFSET)));
        }
        if parts.is_empty() {
            String::new()
        } else {
            format!("?{}", parts.join("&"))
        }
    }
}

/// `GET /v1/billing/account`: balance and lifetime totals
/// (z-billing `GET /v1/accounts/me`, which creates the account on first
/// read).
pub async fn account(
    _auth: AuthUser,
    State(state): State<AppState>,
    headers: HeaderMap,
) -> Result<Response, AppError> {
    forward(&state, &headers, "/v1/accounts/me").await
}

/// `GET /v1/billing/subscription`: plan, status and billing period
/// (z-billing `GET /v1/subscriptions/me`).
pub async fn subscription(
    _auth: AuthUser,
    State(state): State<AppState>,
    headers: HeaderMap,
) -> Result<Response, AppError> {
    forward(&state, &headers, "/v1/subscriptions/me").await
}

/// `GET /v1/billing/transactions?limit&offset`: credit history, newest
/// first (z-billing `GET /v1/credits/transactions`).
pub async fn transactions(
    _auth: AuthUser,
    State(state): State<AppState>,
    headers: HeaderMap,
    Query(page): Query<PageQuery>,
) -> Result<Response, AppError> {
    let path = format!("/v1/credits/transactions{}", page.forwarded());
    forward(&state, &headers, &path).await
}

/// `GET /v1/billing/payments?limit`: Stripe payments (z-billing `GET
/// /v1/payments`). Only `limit` applies there.
pub async fn payments(
    _auth: AuthUser,
    State(state): State<AppState>,
    headers: HeaderMap,
    Query(page): Query<PageQuery>,
) -> Result<Response, AppError> {
    let page = PageQuery {
        limit: page.limit,
        offset: None,
    };
    let path = format!("/v1/payments{}", page.forwarded());
    forward(&state, &headers, &path).await
}

/// The caller's bearer token, which [`AuthUser`] has already checked.
fn bearer(headers: &HeaderMap) -> Result<&str, AppError> {
    headers
        .get(header::AUTHORIZATION)
        .and_then(|value| value.to_str().ok())
        .and_then(|value| value.strip_prefix("Bearer "))
        .ok_or_else(|| AppError::Unauthorized("Missing authorization header".into()))
}

/// GET `path` on z-billing with the caller's token and hand its status
/// and body back.
async fn forward(state: &AppState, headers: &HeaderMap, path: &str) -> Result<Response, AppError> {
    send(state, headers, Method::GET, path, None).await
}

/// `method` `path` on z-billing with the caller's token and `body` as
/// JSON, if any, and hand its status and body back.
async fn send(
    state: &AppState,
    headers: &HeaderMap,
    method: Method,
    path: &str,
    body: Option<Value>,
) -> Result<Response, AppError> {
    let token = bearer(headers)?;
    let url = format!("{}{path}", state.z_billing_url.trim_end_matches('/'));
    let mut request = state
        .billing_client
        .request(method, &url)
        .bearer_auth(token)
        .timeout(UPSTREAM_TIMEOUT);
    if let Some(body) = body {
        request = request.json(&body);
    }
    let unavailable = || AppError::BillingError("Billing service unavailable".into());
    let upstream = request.send().await.map_err(|_| unavailable())?;
    let status = upstream.status();
    if status.is_client_error() || status.is_server_error() {
        return Ok(errors::response(upstream).await);
    }
    if !status.is_success() {
        return Err(unavailable());
    }
    let body = upstream.bytes().await.map_err(|_| unavailable())?;
    Response::builder()
        .status(status)
        .header(header::CONTENT_TYPE, "application/json")
        .body(Body::from(body))
        .map_err(|e| AppError::Internal(format!("billing response: {e}")))
}
