//! LLM proxy handler — receives requests, checks credits, forwards to provider.

use axum::body::Body;
use axum::extract::State;
use axum::http::{header, StatusCode};
use axum::response::{IntoResponse, Response};

use aura_gateway_auth::{AuthUser, AuthUserOrGuest, PUBLIC_GUEST_USER_ID};
use aura_gateway_core::AppError;
use aura_gateway_proxy::{anthropic_compat, billing, providers, stats, storage, stream};

use crate::state::AppState;

mod non_streaming;
mod post_request;
mod request_controls;
mod streaming;
mod upstream_errors;

use self::non_streaming::*;
use self::post_request::*;
use self::request_controls::*;
use self::streaming::*;
use self::upstream_errors::*;

fn is_public_guest(user_id: &str) -> bool {
    user_id == PUBLIC_GUEST_USER_ID
}

/// POST /v1/messages — Anthropic-compatible proxy endpoint.
///
/// Flow:
/// 1. Auth (JWT)
/// 2. Extract model from request body
/// 3. Resolve provider
/// 4. Pre-check credits via zpay
/// 5. [ENRICHMENT HOOK — future: RAG, memory, prompt modification]
/// 6. Forward to provider with platform API key
/// 7. Debit credits + record usage (fire-and-forget)
/// 8. Return response
pub async fn messages(
    auth: AuthUserOrGuest,
    State(state): State<AppState>,
    headers: axum::http::HeaderMap,
    body: bytes::Bytes,
) -> Result<Response, AppError> {
    let request_start = std::time::Instant::now();

    // Rate limit check
    if let Err(retry_after) = state.rate_limiter.check(&auth.user_id) {
        tracing::warn!(user_id = %auth.user_id, retry_after, "Rate limited");
        return Ok((
            StatusCode::TOO_MANY_REQUESTS,
            [
                (header::RETRY_AFTER, retry_after.to_string()),
                (header::CONTENT_TYPE, "application/json".to_string()),
            ],
            Body::from(
                serde_json::json!({
                    "error": {
                        "code": "RATE_LIMITED",
                        "message": format!("Too many requests. Retry after {retry_after} seconds.")
                    }
                })
                .to_string(),
            ),
        )
            .into_response());
    }

    // Parse just the model and stream fields from the request body
    let request_value: serde_json::Value = serde_json::from_slice(&body)
        .map_err(|e| AppError::BadRequest(format!("Invalid JSON: {e}")))?;

    let requested_model = request_value
        .get("model")
        .and_then(|v| v.as_str())
        .ok_or_else(|| AppError::BadRequest("Missing 'model' field".into()))?;

    let is_streaming = request_value
        .get("stream")
        .and_then(|v| v.as_bool())
        .unwrap_or(false);

    // Resolve the Aura-facing model id into an upstream provider/model pair.
    let resolved_model = providers::resolve_model(requested_model)
        .ok_or_else(|| AppError::BadRequest(format!("Unsupported model: {requested_model}")))?;
    let provider = resolved_model.provider;
    anthropic_compat::validate_request(provider, &request_value).map_err(AppError::BadRequest)?;

    // OpenAI rejects function tools + reasoning_effort on /v1/chat/completions
    // for the gpt-5 family; route any tool-bearing OpenAI request through the
    // /v1/responses API instead (which supports tools + reasoning together).
    let openai_api = providers::openai_api_for_request(provider, &request_value);

    // Public-guest requests (from the logged-out aura.ai surface) skip
    // billing entirely — cost is capped by the upstream rate limiter in
    // aura-os-server (3 turns/guest, 30/IP/day, global daily ceiling).
    let is_public_guest = is_public_guest(&auth.user_id);

    // A provider without a key is refused before zpay is asked anything.
    let api_key = resolve_provider_api_key(&state, resolved_model.provider)?;

    if !is_public_guest {
        // Pre-check credits using the zpay pricing table when possible.
        let balance = billing::check_credits(
            &state.zpay_for(&auth.token),
            &auth.user_id,
            0,
            Some(provider.name()),
            Some(requested_model),
        )
        .await?;

        if !balance.sufficient {
            return Err(AppError::InsufficientCredits {
                balance: balance.balance_cents,
                required: balance.required_cents,
            });
        }
    }

    // Extract session context from custom headers (optional, for storage recording)
    let session_ctx = storage::SessionContext::from_headers(&headers);

    // Extract user content from the request for storage (last user message)
    let user_content = anthropic_compat::extract_last_user_text(&request_value);

    // [ENRICHMENT HOOK — v1: pass-through, future: RAG/memory/prompt modification]

    // Forward to provider. Google encodes the model + streaming mode in the
    // URL path, so it is built separately from the static per-provider URLs.
    let upstream_url: String = match provider {
        providers::Provider::OpenAi => providers::openai_endpoint_url(openai_api).to_string(),
        providers::Provider::Xai => providers::xai_endpoint_url(openai_api).to_string(),
        providers::Provider::Google => {
            providers::google_endpoint_url(resolved_model.upstream_model, is_streaming)
        }
        other => providers::provider_url(&other).to_string(),
    };
    let mut upstream_headers = providers::provider_headers(&provider, &api_key)
        .ok_or_else(|| AppError::Internal("Invalid API key format".into()))?;
    if provider == providers::Provider::Anthropic {
        if let Some(inbound_beta) = headers
            .get("anthropic-beta")
            .and_then(|value| value.to_str().ok())
        {
            providers::merge_anthropic_beta_header(&mut upstream_headers, inbound_beta)
                .ok_or_else(|| AppError::Internal("Invalid Anthropic beta header".into()))?;
        }
    }
    let mut upstream_request_value = match openai_api {
        providers::OpenAiApi::Responses => anthropic_compat::anthropic_request_to_responses(
            provider,
            &request_value,
            resolved_model.upstream_model,
        )
        .map_err(AppError::BadRequest)?,
        providers::OpenAiApi::ChatCompletions => anthropic_compat::request_to_upstream(
            provider,
            resolved_model.upstream_model,
            &request_value,
        )
        .map_err(AppError::BadRequest)?,
    };
    apply_provider_request_controls(
        provider,
        openai_api,
        &mut upstream_headers,
        &mut upstream_request_value,
        session_ctx.as_ref(),
    );
    if provider == providers::Provider::Anthropic && !is_public_guest {
        set_anthropic_user_metadata(&mut upstream_request_value, &auth.user_id)?;
    }
    let upstream_body = serde_json::to_vec(&upstream_request_value)
        .map_err(|e| AppError::Internal(format!("Failed to encode upstream body: {e}")))?;

    let upstream_resp = state
        .http_client
        .post(upstream_url)
        .headers(upstream_headers)
        .body(upstream_body)
        .send()
        .await
        .map_err(|e| AppError::ProviderError(format!("Provider unreachable: {e}")))?;

    let upstream_status = upstream_resp.status();
    let provider_name = provider.name();
    // Convert to AuthUser for internal functions (same fields, stricter type).
    let auth = auth.into_auth_user();

    // Normalize upstream failures into Anthropic-compatible error envelopes.
    if !upstream_status.is_success() {
        let error_body = upstream_resp.bytes().await.unwrap_or_default();
        return Ok(normalize_upstream_error(upstream_status, &error_body));
    }

    let provider_request_id = upstream_request_id(&upstream_resp);

    let call = UpstreamCall {
        model: requested_model,
        provider,
        openai_api,
        provider_name,
        upstream_resp,
        provider_request_id,
        session_ctx,
        user_content,
        request_start,
    };
    if is_streaming {
        return handle_streaming(auth, state, call).await;
    }
    handle_non_streaming(auth, state, call).await
}

/// A successful upstream response and what the streaming and
/// non-streaming handlers need to bill, store and return it.
struct UpstreamCall<'a> {
    /// The model the caller asked for (not the upstream alias).
    model: &'a str,
    provider: providers::Provider,
    openai_api: providers::OpenAiApi,
    provider_name: &'a str,
    upstream_resp: reqwest::Response,
    provider_request_id: String,
    session_ctx: Option<storage::SessionContext>,
    user_content: String,
    request_start: std::time::Instant,
}

fn resolve_provider_api_key(
    state: &AppState,
    provider: providers::Provider,
) -> Result<String, AppError> {
    match provider {
        providers::Provider::Anthropic => state
            .anthropic_api_key
            .clone()
            .ok_or_else(|| AppError::BadRequest("Anthropic provider not configured".into())),
        providers::Provider::OpenAi => state
            .openai_api_key
            .clone()
            .ok_or_else(|| AppError::BadRequest("OpenAI provider not configured".into())),
        providers::Provider::Xai => state
            .xai_api_key
            .clone()
            .ok_or_else(|| AppError::BadRequest("xAI provider not configured".into())),
        providers::Provider::Moonshot => state
            .moonshot_api_key
            .clone()
            .ok_or_else(|| AppError::BadRequest("Moonshot provider not configured".into())),
        providers::Provider::Fireworks => state
            .fireworks_api_key
            .clone()
            .ok_or_else(|| AppError::BadRequest("Fireworks provider not configured".into())),
        providers::Provider::DeepSeek => state
            .deepseek_api_key
            .clone()
            .ok_or_else(|| AppError::BadRequest("DeepSeek provider not configured".into())),
        providers::Provider::Google => state
            .google_api_key
            .clone()
            .ok_or_else(|| AppError::BadRequest("Google provider not configured".into())),
    }
}

#[cfg(test)]
pub(crate) mod tests;
