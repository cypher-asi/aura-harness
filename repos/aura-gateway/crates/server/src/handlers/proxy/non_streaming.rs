//! Non-streaming upstream request handling.

use super::*;

/// Handle non-streaming response: read full body, extract usage, debit, return.
pub(super) async fn handle_non_streaming(
    auth: AuthUser,
    state: AppState,
    call: UpstreamCall<'_>,
) -> Result<Response, AppError> {
    let UpstreamCall {
        model,
        provider: _,
        openai_api,
        provider_name,
        upstream_resp,
        provider_request_id,
        session_ctx,
        user_content,
        request_start,
    } = call;
    let response_bytes = upstream_resp
        .bytes()
        .await
        .map_err(|e| AppError::ProviderError(format!("Failed to read provider response: {e}")))?;

    let upstream_value: serde_json::Value = serde_json::from_slice(&response_bytes)
        .map_err(|e| AppError::ProviderError(format!("Provider returned invalid JSON: {e}")))?;
    let provider_reported_cost_ticks = upstream_value
        .pointer("/usage/cost_in_usd_ticks")
        .and_then(|value| value.as_u64());
    let provider_reported_cost_cents =
        provider_reported_cost_ticks.and_then(billing::marked_up_cost_cents_from_usd_ticks);
    let provider_reported_cost_microusd =
        provider_reported_cost_ticks.and_then(billing::provider_cost_microusd_from_usd_ticks);
    let response_value = match openai_api {
        providers::OpenAiApi::Responses => {
            anthropic_compat::openai_responses_to_anthropic(&upstream_value, model)
                .map_err(AppError::ProviderError)?
        }
        providers::OpenAiApi::ChatCompletions => anthropic_compat::response_from_upstream(
            provider_from_name(provider_name),
            model,
            &upstream_value,
        )
        .map_err(AppError::ProviderError)?,
    };
    let normalized_response_bytes = serde_json::to_vec(&response_value)
        .map_err(|e| AppError::Internal(format!("Failed to encode normalized response: {e}")))?;

    let input_tokens = response_value
        .pointer("/usage/input_tokens")
        .and_then(|v| v.as_u64())
        .unwrap_or(0);

    let output_tokens = response_value
        .pointer("/usage/output_tokens")
        .and_then(|v| v.as_u64())
        .unwrap_or(0);
    let cache_creation_input_tokens = response_value
        .pointer("/usage/cache_creation_input_tokens")
        .and_then(|v| v.as_u64())
        .unwrap_or(0);
    let cache_read_input_tokens = response_value
        .pointer("/usage/cache_read_input_tokens")
        .and_then(|v| v.as_u64())
        .unwrap_or(0);
    let cache_creation_5m_input_tokens = response_value
        .pointer("/usage/cache_creation/ephemeral_5m_input_tokens")
        .and_then(|v| v.as_u64())
        .unwrap_or(0);
    let cache_creation_1h_input_tokens = response_value
        .pointer("/usage/cache_creation/ephemeral_1h_input_tokens")
        .and_then(|v| v.as_u64())
        .unwrap_or(0);
    let web_search_requests = response_value
        .pointer("/usage/server_tool_use/web_search_requests")
        .and_then(|v| v.as_u64())
        .unwrap_or(0);
    let web_fetch_requests = response_value
        .pointer("/usage/server_tool_use/web_fetch_requests")
        .and_then(|v| v.as_u64())
        .unwrap_or(0);
    let code_execution_requests = response_value
        .pointer("/usage/server_tool_use/code_execution_requests")
        .and_then(|v| v.as_u64())
        .unwrap_or(0);
    let service_tier = response_value
        .pointer("/usage/service_tier")
        .and_then(|v| v.as_str())
        .map(str::to_string);
    let inference_geo = response_value
        .pointer("/usage/inference_geo")
        .and_then(|v| v.as_str())
        .map(str::to_string);
    let speed = response_value
        .pointer("/usage/speed")
        .and_then(|v| v.as_str())
        .map(str::to_string);

    let org_id_ref = session_ctx.as_ref().and_then(|c| c.org_id.as_deref());
    let project_id_ref = session_ctx.as_ref().and_then(|c| c.project_id.as_deref());
    let agent_id_ref = session_ctx
        .as_ref()
        .and_then(|c| c.project_agent_id.as_deref());

    let duration_ms = request_start.elapsed().as_millis() as u64;

    spawn_post_request_tasks(
        &state,
        &auth.user_id,
        org_id_ref,
        project_id_ref,
        agent_id_ref,
        provider_name,
        model,
        billing::UsageCostInput {
            input_tokens,
            output_tokens,
            cache_creation_input_tokens,
            cache_creation_5m_input_tokens,
            cache_creation_1h_input_tokens,
            cache_read_input_tokens,
            web_search_requests,
            web_fetch_requests,
            code_execution_requests,
            service_tier,
            inference_geo,
            speed,
        },
        provider_reported_cost_cents,
        provider_reported_cost_microusd,
        duration_ms,
        billing_event_id(provider_name, &provider_request_id),
    );

    // Store messages to aura-storage if session context is present
    if let Some(ctx) = session_ctx {
        if let (Some(ref storage_url), Some(ref storage_token)) =
            (&state.aura_storage_url, &state.aura_storage_token)
        {
            let assistant_content = anthropic_compat::extract_response_text(&response_value);

            let client = state.http_client.clone();
            let url = storage_url.clone();
            let token = storage_token.clone();
            let user_id = auth.user_id.clone();
            crate::background::spawn(async move {
                storage::store_events(
                    &client,
                    &url,
                    &token,
                    &ctx,
                    &storage::SessionEvents {
                        user_id: &user_id,
                        user_content: &user_content,
                        assistant_content: &assistant_content,
                        thinking: None,
                        input_tokens,
                        output_tokens,
                    },
                )
                .await;
            });
        }
    }

    let max_tokens = providers::max_context_tokens(model);
    let context_usage = if max_tokens > 0 {
        input_tokens as f64 / max_tokens as f64
    } else {
        0.0
    };

    Ok((
        StatusCode::OK,
        [
            (header::CONTENT_TYPE, "application/json".to_string()),
            (
                header::HeaderName::from_static("x-context-usage"),
                format!("{context_usage:.4}"),
            ),
            (
                header::HeaderName::from_static("x-model-max-tokens"),
                max_tokens.to_string(),
            ),
            (
                header::HeaderName::from_static("x-request-id"),
                provider_request_id,
            ),
        ],
        Body::from(normalized_response_bytes),
    )
        .into_response())
}
