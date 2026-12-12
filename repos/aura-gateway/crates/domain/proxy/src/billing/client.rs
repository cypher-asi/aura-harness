//! z-billing HTTP client: credit pre-checks and usage reporting.

use aura_gateway_core::AppError;

use super::{CheckBalanceResponse, ImageUsage, LlmUsage, UsageResponse};

/// The name the gateway reports itself by to z-billing (`X-Service-Name`):
/// z-billing labels its usage events with it and takes cost telemetry
/// only from this service. A per-service key in z-billing's
/// `SERVICE_API_KEYS` must carry the same name.
pub const SERVICE_NAME: &str = "aura-gateway";

/// Pre-check whether a user has sufficient credits.
pub async fn check_credits(
    client: &reqwest::Client,
    billing_url: &str,
    api_key: &str,
    user_id: &str,
    required_cents: i64,
    provider: Option<&str>,
    model: Option<&str>,
) -> Result<CheckBalanceResponse, AppError> {
    let url = format!("{billing_url}/v1/usage/check");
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

    let resp = client
        .post(&url)
        .header("x-api-key", api_key)
        .header("x-service-name", SERVICE_NAME)
        .json(&request_body)
        .send()
        .await
        .map_err(|e| AppError::BillingError(format!("z-billing unreachable: {e}")))?;

    if !resp.status().is_success() {
        let status = resp.status();
        let body = resp.text().await.unwrap_or_default();
        return Err(AppError::BillingError(format!(
            "z-billing check failed ({status}): {body}"
        )));
    }

    resp.json::<CheckBalanceResponse>()
        .await
        .map_err(|e| AppError::BillingError(format!("z-billing response parse error: {e}")))
}

/// Report image generation usage and debit a flat cost.
pub async fn report_image_usage(
    client: &reqwest::Client,
    billing_url: &str,
    api_key: &str,
    usage: &ImageUsage<'_>,
) -> Result<UsageResponse, AppError> {
    let url = format!("{billing_url}/v1/usage");

    let resp = client
        .post(&url)
        .header("x-api-key", api_key)
        .header("x-service-name", SERVICE_NAME)
        .json(&serde_json::json!({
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
        }))
        .send()
        .await
        .map_err(|e| AppError::BillingError(format!("z-billing unreachable: {e}")))?;

    if !resp.status().is_success() {
        let status = resp.status();
        let body = resp.text().await.unwrap_or_default();
        tracing::warn!(status = %status, body = %body, "z-billing image usage report failed");
        return Err(AppError::BillingError(format!(
            "z-billing usage report failed ({status})"
        )));
    }

    resp.json::<UsageResponse>()
        .await
        .map_err(|e| AppError::BillingError(format!("z-billing response parse error: {e}")))
}

/// Report LLM usage and debit credits.
pub async fn report_usage(
    client: &reqwest::Client,
    billing_url: &str,
    api_key: &str,
    usage: LlmUsage<'_>,
) -> Result<UsageResponse, AppError> {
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
    let url = format!("{billing_url}/v1/usage");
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

    let resp = client
        .post(&url)
        .header("x-api-key", api_key)
        .header("x-service-name", SERVICE_NAME)
        .json(&body)
        .send()
        .await
        .map_err(|e| AppError::BillingError(format!("z-billing unreachable: {e}")))?;

    if !resp.status().is_success() {
        let status = resp.status();
        let body = resp.text().await.unwrap_or_default();
        tracing::warn!(status = %status, body = %body, "z-billing usage report failed");
        return Err(AppError::BillingError(format!(
            "z-billing usage report failed ({status})"
        )));
    }

    resp.json::<UsageResponse>()
        .await
        .map_err(|e| AppError::BillingError(format!("z-billing response parse error: {e}")))
}
