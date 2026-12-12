//! zpay HTTP client: credit pre-checks and usage reporting, as the user.
//!
//! Every call carries the signed-in user's own bearer token (their zauth
//! access token) and nothing of the gateway's: no API key, no service
//! name. zpay decides from that token whose account is checked or
//! debited; the `user_id` in each body is the gateway's view of the same
//! user, for zpay to match against the token.
//!
//! Failure modes:
//! - zpay refusing the token on a credit check (401 or 403) is
//!   [`AppError::Forbidden`]: the user is signed in to the gateway, but
//!   zpay won't bill that sign-in. It is not a 401, so clients don't take
//!   it for an expired sign-in.
//! - zpay unreachable, slower than [`ZPAY_TIMEOUT`], answering anything
//!   else that isn't a success, or answering unreadably is
//!   [`AppError::BillingError`] (503). Model calls fail closed on it.
//! - A debit runs after the answer is done, with the same token. A zauth
//!   token lives 15 minutes, so a long request's debit can meet an expired
//!   token; it fails like any refused debit and is logged with its
//!   `event_id`.

use std::time::Duration;

use aura_gateway_core::AppError;
use reqwest::StatusCode;

use super::{CheckBalanceResponse, ImageUsage, LlmUsage, UsageResponse};

/// How long zpay has to answer a check or a debit.
pub const ZPAY_TIMEOUT: Duration = Duration::from_secs(10);

/// zpay as one signed-in user reaches it: the HTTP client, zpay's origin
/// and that user's bearer token. `Debug` never shows the token.
#[derive(Clone)]
pub struct Zpay {
    client: reqwest::Client,
    url: String,
    user_token: String,
}

impl Zpay {
    /// zpay at `url` (such as `https://zpay.zero.tech`), called with
    /// `user_token`, the token the user signed in to the gateway with.
    pub fn new(client: reqwest::Client, url: &str, user_token: &str) -> Self {
        Self {
            client,
            url: url.trim_end_matches('/').to_string(),
            user_token: user_token.to_string(),
        }
    }

    fn post(&self, path: &str) -> reqwest::RequestBuilder {
        self.client
            .post(format!("{}{path}", self.url))
            .bearer_auth(&self.user_token)
            .timeout(ZPAY_TIMEOUT)
    }
}

impl std::fmt::Debug for Zpay {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Zpay")
            .field("url", &self.url)
            .field("user_token", &"redacted")
            .finish_non_exhaustive()
    }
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

    let resp = zpay
        .post("/v1/usage/check")
        .json(&request_body)
        .send()
        .await
        .map_err(unreachable)?;

    let status = resp.status();
    if status == StatusCode::UNAUTHORIZED || status == StatusCode::FORBIDDEN {
        tracing::warn!(%status, user_id, "zpay refused the user's token for a credit check");
        return Err(AppError::Forbidden(format!(
            "zpay refused this sign-in for billing ({status})"
        )));
    }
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
    let resp = zpay
        .post("/v1/usage")
        .json(body)
        .send()
        .await
        .map_err(unreachable)?;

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
