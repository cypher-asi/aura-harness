//! Streaming (SSE) upstream request handling.

use super::*;

/// Handle streaming response: tee SSE stream to client while capturing billing data.
pub(super) async fn handle_streaming(
    auth: AuthUser,
    state: AppState,
    call: UpstreamCall<'_>,
) -> Result<Response, AppError> {
    let UpstreamCall {
        model,
        provider,
        openai_api,
        provider_name,
        upstream_resp,
        provider_request_id,
        session_ctx,
        user_content,
        request_start,
    } = call;
    let model_owned = model.to_string();
    let provider_owned = provider_name.to_string();
    let (tee_stream, usage_rx) = stream::proxy_stream(
        provider,
        openai_api,
        model,
        upstream_resp,
        provider_request_id.clone(),
    );

    // Spawn task to handle billing + storage after stream completes
    let billing_state = state.clone();
    let user_id = auth.user_id.clone();
    let billed_auth = auth.clone();
    let stream_org_id = session_ctx.as_ref().and_then(|c| c.org_id.clone());
    let stream_project_id = session_ctx.as_ref().and_then(|c| c.project_id.clone());
    let stream_agent_id = session_ctx
        .as_ref()
        .and_then(|c| c.project_agent_id.clone());
    let billing_provider_request_id = provider_request_id.clone();
    crate::background::spawn(async move {
        if let Ok(usage) = usage_rx.await {
            let duration_ms = request_start.elapsed().as_millis() as u64;
            let model = usage.model.as_deref().unwrap_or(&model_owned);
            spawn_post_request_tasks(
                &billing_state,
                &billed_auth,
                stream_org_id.as_deref(),
                stream_project_id.as_deref(),
                stream_agent_id.as_deref(),
                &provider_owned,
                model,
                billing::UsageCostInput {
                    input_tokens: usage.input_tokens,
                    output_tokens: usage.output_tokens,
                    cache_creation_input_tokens: usage.cache_creation_input_tokens,
                    cache_creation_5m_input_tokens: usage.cache_creation_5m_input_tokens,
                    cache_creation_1h_input_tokens: usage.cache_creation_1h_input_tokens,
                    cache_read_input_tokens: usage.cache_read_input_tokens,
                    web_search_requests: usage.web_search_requests,
                    web_fetch_requests: usage.web_fetch_requests,
                    code_execution_requests: usage.code_execution_requests,
                    service_tier: usage.service_tier.clone(),
                    inference_geo: usage.inference_geo.clone(),
                    speed: usage.speed.clone(),
                },
                usage.provider_reported_cost_cents,
                usage.provider_reported_cost_microusd,
                duration_ms,
                billing_event_id(&provider_owned, &billing_provider_request_id),
            );

            // Store messages to aura-storage if session context is present
            if usage.completed {
                if let Some(ctx) = session_ctx {
                    if let (Some(ref storage_url), Some(ref storage_token)) = (
                        &billing_state.aura_storage_url,
                        &billing_state.aura_storage_token,
                    ) {
                        storage::store_events(
                            &billing_state.http_client,
                            storage_url,
                            storage_token,
                            &ctx,
                            &storage::SessionEvents {
                                user_id: &user_id,
                                user_content: &user_content,
                                assistant_content: "[streamed response]",
                                thinking: None,
                                input_tokens: usage.input_tokens,
                                output_tokens: usage.output_tokens,
                            },
                        )
                        .await;
                    }
                }
            }
        }
    });

    let max_tokens = providers::max_context_tokens(model);
    let body = Body::from_stream(tee_stream);

    Ok((
        StatusCode::OK,
        [
            (header::CONTENT_TYPE, "text/event-stream".to_string()),
            (header::CACHE_CONTROL, "no-cache".to_string()),
            (
                header::HeaderName::from_static("x-accel-buffering"),
                "no".to_string(),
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
        body,
    )
        .into_response())
}
