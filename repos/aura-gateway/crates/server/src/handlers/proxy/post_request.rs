//! Post-request work: usage stats, billing, and artifact storage.

use super::*;

/// Fire-and-forget tasks: debit z-billing + record to aura-network.
#[allow(clippy::too_many_arguments)]
pub(super) fn spawn_post_request_tasks(
    state: &AppState,
    user_id: &str,
    org_id: Option<&str>,
    project_id: Option<&str>,
    agent_id: Option<&str>,
    provider_name: &str,
    model: &str,
    usage: billing::UsageCostInput,
    provider_reported_cost_cents: Option<i64>,
    provider_reported_cost_microusd: Option<i64>,
    duration_ms: u64,
    event_id: String,
) {
    let model_owned = model.to_string();
    let user_id_owned = user_id.to_string();
    let provider_owned = provider_name.to_string();
    let org_id_owned = org_id.map(String::from);
    let project_id_owned = project_id.map(String::from);
    let agent_id_owned = agent_id.map(String::from);
    let static_estimate = billing::estimate_usage_cost(provider_name, model, &usage);
    let has_detailed_cost_override = usage.cache_creation_input_tokens > 0
        || usage.cache_creation_5m_input_tokens > 0
        || usage.cache_creation_1h_input_tokens > 0
        || usage.cache_read_input_tokens > 0
        || usage.web_search_requests > 0
        || matches!(
            usage.service_tier.as_deref(),
            Some("priority") | Some("fast")
        )
        || usage.inference_geo.as_deref() == Some("us")
        || usage.speed.as_deref() == Some("fast");
    let cost_cents = provider_reported_cost_cents.or_else(|| {
        has_detailed_cost_override
            .then(|| static_estimate.map(|estimate| estimate.billed_cost_cents))
            .flatten()
    });
    let estimated_provider_cost_microusd = provider_reported_cost_microusd
        .or_else(|| static_estimate.map(|estimate| estimate.provider_cost_microusd));
    let cost_estimate_source = if provider_reported_cost_microusd.is_some() {
        "provider_reported"
    } else {
        "static_model_rates"
    };
    let markup_bps = static_estimate.map_or(2_000, |estimate| estimate.markup_bps);
    let metadata = serde_json::json!({
        "org_id": org_id,
        "project_id": project_id,
        "agent_id": agent_id,
        "cost_observability": {
            "schema_version": 1,
            "estimated_provider_cost_microusd": estimated_provider_cost_microusd,
            "estimate_source": cost_estimate_source,
            "pricing_source": billing::PRICING_SOURCE,
            "markup_bps": markup_bps,
            "uncached_input_tokens": usage.input_tokens,
            "output_tokens": usage.output_tokens,
            "cache_creation_input_tokens": usage.cache_creation_input_tokens,
            "cache_creation_5m_input_tokens": usage.cache_creation_5m_input_tokens,
            "cache_creation_1h_input_tokens": usage.cache_creation_1h_input_tokens,
            "cache_read_input_tokens": usage.cache_read_input_tokens,
            "web_search_requests": usage.web_search_requests,
            "web_fetch_requests": usage.web_fetch_requests,
            "code_execution_requests": usage.code_execution_requests,
            "service_tier": usage.service_tier.clone(),
            "inference_geo": usage.inference_geo.clone(),
            "speed": usage.speed.clone(),
        }
    });
    let input_tokens = usage.input_tokens;
    let output_tokens = usage.output_tokens;

    // Debit z-billing (skip for public-guest — no billing account)
    if !is_public_guest(user_id) {
        let client = state.http_client.clone();
        let billing_url = state.z_billing_url.clone();
        let billing_key = state.z_billing_api_key.clone();
        let user_id = user_id_owned.clone();
        let model = model_owned.clone();
        let provider = provider_owned.clone();
        let metadata = metadata.clone();
        crate::background::spawn(async move {
            if let Err(e) = billing::report_usage(
                &client,
                &billing_url,
                &billing_key,
                billing::LlmUsage {
                    event_id: &event_id,
                    user_id: &user_id,
                    provider: &provider,
                    model: &model,
                    input_tokens,
                    output_tokens,
                    cost_cents,
                    metadata: Some(metadata),
                },
            )
            .await
            {
                tracing::warn!(error = %e, "Failed to debit credits via z-billing");
            }
        });
    }

    // The public guest is an intentional synthetic identity with no
    // aura-network users-table row.
    if is_public_guest(user_id) {
        tracing::debug!(model = %model_owned, "Skipping persisted usage for public guest");
        return;
    }

    if let (Some(ref network_url), Some(ref network_token)) =
        (&state.aura_network_url, &state.aura_network_token)
    {
        let client = state.http_client.clone();
        let url = network_url.clone();
        let token = network_token.clone();
        let user_id = user_id_owned;
        let model = model_owned;
        crate::background::spawn(async move {
            stats::record_usage(
                &client,
                &url,
                &token,
                &user_id,
                org_id_owned.as_deref(),
                project_id_owned.as_deref(),
                agent_id_owned.as_deref(),
                &model,
                input_tokens,
                output_tokens,
                // Prefer the cache-aware cost (model-specific rate
                // accounting for cache create/read tokens) computed
                // above for z-billing. Fall back to the legacy flat
                // estimate so the cost field stays populated for
                // providers/models that lack a price entry.
                cost_cents
                    .map(|c| c as f64 / 100.0)
                    .unwrap_or((input_tokens + output_tokens) as f64 * 0.00001),
                duration_ms,
            )
            .await;
        });
    }
}

pub(super) fn upstream_request_id(response: &reqwest::Response) -> String {
    response
        .headers()
        .get("x-request-id")
        .or_else(|| response.headers().get("request-id"))
        .and_then(|value| value.to_str().ok())
        .map(str::trim)
        .filter(|value| !value.is_empty())
        .map(str::to_string)
        .unwrap_or_else(|| uuid::Uuid::new_v4().to_string())
}

pub(super) fn billing_event_id(provider: &str, provider_request_id: &str) -> String {
    format!("llm:{provider}:{provider_request_id}")
}
