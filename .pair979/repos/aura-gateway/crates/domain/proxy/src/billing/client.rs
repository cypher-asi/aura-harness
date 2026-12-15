//! zpay HTTP client: credit pre-checks and usage reporting, as the
//! gateway's own zauth service.
//!
//! Every call carries the gateway's zauth service token (audience `zpay`,
//! from [`ServiceToken`]) as `Authorization: Bearer`, and nothing else
//! authenticates it: no shared key, no service name, never the user's
//! token. zpay lets that one service identity call its usage endpoints
//! for any user; the `user_id` in each body names whose account is
//! checked or debited.
//!
//! Failure modes, each [`AppError::BillingError`] (503
//! `BILLING_UNAVAILABLE`), so a credit check fails closed and a debit
//! after the answer is logged with its `event_id`:
//! - No token: the sign-in isn't configured, or zauth refused it or was
//!   unreachable. zpay isn't called.
//! - zpay answering 401: the token is dropped, a new one is fetched and
//!   the call is retried once; a second 401 is billing unavailable.
//! - zpay answering 403: zpay doesn't allow the gateway's identity (its
//!   aura-gateway `identity_id` setting is missing or different). Not
//!   retried.
//! - zpay unreachable, slower than [`ZPAY_TIMEOUT`], answering anything
//!   else that isn't a success, or answering unreadably.

use std::time::Duration;

use aura_gateway_core::AppError;
use reqwest::StatusCode;

use super::{CheckBalanceResponse, ImageUsage, LlmUsage, UsageResponse};
use crate::zauth::ServiceToken;

/// How long zpay has to answer a check or a debit.
pub const ZPAY_TIMEOUT: Duration = Duration::from_secs(10);

/// zpay as the gateway reaches it: the HTTP client, zpay's origin and the
/// gateway's service token. Cheap to clone; clones share the cached
/// token. `Debug` never shows a token.
#[derive(Clone, Debug)]
pub struct Zpay {
    client: reqwest::Client,
    url: String,
    token: ServiceToken,
}

impl Zpay {
    /// zpay at `url` (such as `https://zpay.zero.tech`), called with the
    /// service token `token`.
    pub fn new(client: reqwest::Client, url: &str, token: ServiceToken) -> Self {
        Self {
            client,
            url: url.trim_end_matches('/').to_string(),
            token,
        }
    }

    /// zpay's origin, without a trailing `/`.
    pub fn url(&self) -> &str {
        &self.url
    }

    /// POST `body` to `path` with the service token, fetching a new token
    /// and retrying once on a 401. A 401 after the retry, a 403 and a 503
    /// are billing unavailable; any other answer is the caller's.
    async fn post(
        &self,
        path: &str,
        body: &serde_json::Value,
    ) -> Result<reqwest::Response, AppError> {
        let mut retried = false;
        loop {
            let token = self.token.token().await.map_err(|e| {
                tracing::error!(error = %e, "No zauth service token for zpay");
                AppError::BillingError(format!("zauth sign-in for zpay failed: {e}"))
            })?;
            let resp = self
                .client
                .post(format!("{}{path}", self.url))
                .bearer_auth(&token)
                .timeout(ZPAY_TIMEOUT)
                .json(body)
                .send()
                .await
                .map_err(unreachable)?;
            if resp.status() == StatusCode::UNAUTHORIZED && !retried {
                tracing::warn!(
                    path,
                    "zpay refused the service token (401); retrying once with a new one"
                );
                self.token.invalidate(&token).await;
                retried = true;
                continue;
            }
            return refused(path, resp).await;
        }
    }
}

/// `resp` unless zpay refused the gateway itself (401, 403) or couldn't
/// check its token (503).
async fn refused(path: &str, resp: reqwest::Response) -> Result<reqwest::Response, AppError> {
    let status = resp.status();
    let reason = match status {
        StatusCode::UNAUTHORIZED => "zpay refused a fresh service token too",
        StatusCode::FORBIDDEN => {
            "zpay does not allow the gateway's zauth identity: its aura-gateway identity_id \
             is missing or another one"
        }
        StatusCode::SERVICE_UNAVAILABLE => "zpay is unavailable (it may not reach zauth)",
        _ => return Ok(resp),
    };
    let detail = resp.text().await.unwrap_or_default();
    tracing::error!(path, %status, detail = %detail, "{reason}");
    Err(AppError::BillingError(format!("{reason} ({status})")))
}

/// Pre-check whether a user has sufficient credits.
pub async fn check_credits(
    zpay: &Zpay,
    user_id: &str,
    required_cents: i64,
    provider: Option<&str>,
    model: Option<&str>,
) -> Result<CheckBalanceResponse, AppError> {
    let mut request_body = serde_json::json!({
        "user_id": user_id,
        "required_cents": required_cents
    });
    if let Some(provider) = provider {
        request_body["provider"] = serde_json::Value::String(provider.to_string());
    }
    if let Some(model) = model {
        request_body["model"] = serde_json::Value::String(model.to_string());
    }

    let resp = zpay.post("/v1/usage/check", &request_body).await?;

    let status = resp.status();
    if !status.is_success() {
        let body = resp.text().await.unwrap_or_default();
        return Err(AppError::BillingError(format!(
            "zpay check failed ({status}): {body}"
        )));
    }

    resp.json::<CheckBalanceResponse>()
        .await
        .map_err(|e| AppError::BillingError(format!("zpay response parse error: {e}")))
}

/// Report image generation usage and debit a flat cost.
pub async fn report_image_usage(
    zpay: &Zpay,
    usage: &ImageUsage<'_>,
) -> Result<UsageResponse, AppError> {
    let body = serde_json::json!({
        "event_id": usage.event_id,
        "user_id": usage.user_id,
        "cost_cents": usage.cost_cents,
        "metric": {
            "type": "llm_tokens",
            "provider": usage.provider,
            "model": usage.model,
            "input_tokens": 0,
            "output_tokens": 0
        }
    });
    debit(zpay, usage.event_id, &body).await
}

/// Report LLM usage and debit credits.
pub async fn report_usage(zpay: &Zpay, usage: LlmUsage<'_>) -> Result<UsageResponse, AppError> {
    let LlmUsage {
        event_id,
        user_id,
        provider,
        model,
        input_tokens,
        output_tokens,
        cost_cents,
        metadata,
    } = usage;
    let mut body = serde_json::json!({
        "event_id": event_id,
        "user_id": user_id,
        "metric": {
            "type": "llm_tokens",
            "provider": provider,
            "model": model,
            "input_tokens": input_tokens,
            "output_tokens": output_tokens
        }
    });
    if let Some(cost_cents) = cost_cents {
        body["cost_cents"] = serde_json::Value::from(cost_cents);
    }
    if let Some(metadata) = metadata {
        body["metadata"] = metadata;
    }
    debit(zpay, event_id, &body).await
}

/// `POST /v1/usage` with `body`, the usage event `event_id`.
async fn debit(
    zpay: &Zpay,
    event_id: &str,
    body: &serde_json::Value,
) -> Result<UsageResponse, AppError> {
    let resp = zpay.post("/v1/usage", body).await?;

    let status = resp.status();
    if !status.is_success() {
        let body = resp.text().await.unwrap_or_default();
        tracing::warn!(%status, event_id, body = %body, "zpay usage report failed");
        return Err(AppError::BillingError(format!(
            "zpay usage report failed ({status})"
        )));
    }

    resp.json::<UsageResponse>()
        .await
        .map_err(|e| AppError::BillingError(format!("zpay response parse error: {e}")))
}

fn unreachable(e: reqwest::Error) -> AppError {
    AppError::BillingError(format!("zpay unreachable: {e}"))
}

#[cfg(test)]
mod tests;
