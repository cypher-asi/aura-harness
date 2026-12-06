//! Pricing a usage event, recording it and describing it.

use crate::error::ApiError;
use crate::state::AppState;
use z_billing_core::{
    AgentId, CreditTransaction, LlmProvider, TokenDirection, UsageEvent, UsageMetric, UsageSource,
    UserId,
};

use super::{
    forward_to_lago_with_retry, trigger_auto_refill, UsageMetricRequest, UsageRequest,
    API_CALLS_PER_CREDIT,
};

// ============================================================================
// Helper Functions
// ============================================================================

/// Check if auto-refill should be triggered and spawn the task if needed.
pub(super) fn maybe_trigger_auto_refill(
    state: &AppState,
    account: &z_billing_core::Account,
    user_id: UserId,
    balance: i64,
) {
    let Some(auto_refill) = &account.auto_refill else {
        return;
    };

    if !auto_refill.enabled || balance >= auto_refill.trigger_below_cents {
        return;
    }

    let stripe = state.stripe.clone();
    let store = state.store.clone();
    let refill_amount = auto_refill.refill_amount_cents;
    let customer_id = account.stripe_customer_id.clone();

    tokio::spawn(async move {
        if let Err(e) = trigger_auto_refill(
            stripe.as_deref(),
            store.as_ref(),
            user_id,
            customer_id,
            refill_amount,
        )
        .await
        {
            tracing::warn!(
                user_id = %user_id,
                error = %e,
                "Failed to trigger auto-refill"
            );
        }
    });
}

/// Forward usage to Lago if configured (with retries).
pub(super) fn maybe_forward_to_lago(
    state: &AppState,
    event_id: &str,
    user_id: UserId,
    agent_id: Option<&str>,
    metric: &UsageMetricRequest,
) {
    let Some(lago) = &state.lago else {
        return;
    };

    let lago = lago.clone();
    let event_id = event_id.to_string();
    let user_id_str = user_id.to_string();
    let agent_id = agent_id.map(String::from);
    let metric = metric.clone();

    tokio::spawn(async move {
        if let Err(e) =
            forward_to_lago_with_retry(&lago, &event_id, &user_id_str, agent_id.as_deref(), &metric)
                .await
        {
            tracing::error!(
                event_id = %event_id,
                error = %e,
                "Failed to forward usage to Lago after all retries"
            );
        }
    });
}

pub(super) async fn process_single_usage(
    state: &AppState,
    service_name: &str,
    body: UsageRequest,
) -> Result<i64, ApiError> {
    let user_id = body
        .user_id
        .parse()
        .map_err(|_| ApiError::BadRequest("Invalid user ID".into()))?;

    let agent_id = body
        .agent_id
        .clone()
        .map(|id| id.parse::<AgentId>())
        .transpose()
        .map_err(|_| ApiError::BadRequest("Invalid agent ID".into()))?;

    let account = state
        .store
        .get_account(&user_id)?
        .ok_or_else(|| ApiError::NotFound("Account not found".into()))?;
    let zero_pro_user = usage_zero_pro_user(&body);

    let cost_cents = body
        .cost_cents
        .unwrap_or_else(|| calculate_cost(&state.config.pricing, zero_pro_user, &body.metric));

    if cost_cents < 0 {
        return Err(ApiError::BadRequest(
            "cost_cents must not be negative".into(),
        ));
    }

    let (metric, quantity) = convert_metric(&body.metric);
    let event = UsageEvent {
        event_id: body.event_id.clone(),
        user_id,
        agent_id,
        source: UsageSource::Custom(service_name.to_string()),
        metric,
        quantity,
        cost_cents,
        timestamp: chrono::Utc::now(),
        metadata: body.metadata.clone(),
    };

    let new_balance = account.balance_cents - cost_cents;
    let description = format_usage_description(&body.metric, service_name);
    let tx = CreditTransaction::usage(user_id, cost_cents, new_balance, description, body.metadata);

    state.store.process_usage(&event, &tx)?;

    Ok(cost_cents)
}

pub(super) fn calculate_cost(
    pricing: &z_billing_core::PricingConfig,
    zero_pro_user: bool,
    metric: &UsageMetricRequest,
) -> i64 {
    match metric {
        UsageMetricRequest::LlmTokens {
            provider,
            model,
            input_tokens,
            output_tokens,
        } => pricing.calculate_llm_cost_for_zero_pro_user(
            provider,
            model,
            *input_tokens,
            *output_tokens,
            zero_pro_user,
        ),
        UsageMetricRequest::Compute {
            cpu_hours,
            memory_gb_hours,
        } => pricing.calculate_compute_cost(*cpu_hours, *memory_gb_hours),
        UsageMetricRequest::ApiCalls { count, .. } => {
            // Convert API calls to credits using the configured rate, minimum 1 credit
            #[allow(clippy::cast_possible_wrap)]
            std::cmp::max(1, (*count as i64) / (API_CALLS_PER_CREDIT as i64))
        }
    }
}

pub(super) fn usage_zero_pro_user(req: &UsageRequest) -> bool {
    req.zero_pro_user
        .or_else(|| metadata_bool(&req.metadata, "zero_pro_user"))
        .or_else(|| metadata_bool(&req.metadata, "zeroProUser"))
        .or_else(|| metadata_bool(&req.metadata, "is_zero_pro"))
        .or_else(|| metadata_bool(&req.metadata, "isZeroPro"))
        .unwrap_or(false)
}

pub(super) fn metadata_bool(metadata: &serde_json::Value, key: &str) -> Option<bool> {
    metadata
        .as_object()
        .and_then(|object| object.get(key))
        .and_then(serde_json::Value::as_bool)
}

#[allow(clippy::cast_precision_loss)]
pub(super) fn append_cost_observability_properties(
    props: &mut serde_json::Value,
    metadata: &serde_json::Value,
    billed_cost_cents: i64,
    service_name: &str,
) {
    // Cost telemetry is a trusted contract with aura-router. Do not flatten
    // arbitrary service metadata into Mixpanel, where it could create an
    // unbounded property schema or spoof financial metrics.
    if service_name != "aura-router" {
        return;
    }
    let Some(target) = props.as_object_mut() else {
        return;
    };
    let Some(cost) = metadata
        .get("cost_observability")
        .and_then(serde_json::Value::as_object)
    else {
        return;
    };

    for key in ["org_id", "project_id", "agent_id"] {
        if let Some(value) = metadata.get(key).and_then(serde_json::Value::as_str) {
            target.insert(key.to_string(), serde_json::json!(value));
        }
    }
    for key in [
        "estimate_source",
        "pricing_source",
        "service_tier",
        "inference_geo",
        "speed",
    ] {
        if let Some(value) = cost.get(key).and_then(serde_json::Value::as_str) {
            target.insert(key.to_string(), serde_json::json!(value));
        }
    }
    for key in [
        "schema_version",
        "markup_bps",
        "uncached_input_tokens",
        "output_tokens",
        "cache_creation_input_tokens",
        "cache_creation_5m_input_tokens",
        "cache_creation_1h_input_tokens",
        "cache_read_input_tokens",
        "web_search_requests",
        "web_fetch_requests",
        "code_execution_requests",
    ] {
        if let Some(value) = cost.get(key).and_then(serde_json::Value::as_u64) {
            target.insert(key.to_string(), serde_json::json!(value));
        }
    }

    let Some(provider_cost_microusd) = cost
        .get("estimated_provider_cost_microusd")
        .and_then(serde_json::Value::as_i64)
        .filter(|value| *value >= 0)
    else {
        return;
    };
    let billed_cost_microusd = billed_cost_cents.saturating_mul(10_000);
    let margin_microusd = billed_cost_microusd.saturating_sub(provider_cost_microusd);

    target.insert("has_provider_cost_estimate".into(), serde_json::json!(true));
    target.insert(
        "estimated_provider_cost_microusd".into(),
        serde_json::json!(provider_cost_microusd),
    );
    target.insert(
        "estimated_provider_cost_cents".into(),
        serde_json::json!(provider_cost_microusd as f64 / 10_000.0),
    );
    target.insert(
        "estimated_gross_margin_microusd".into(),
        serde_json::json!(margin_microusd),
    );
    target.insert(
        "estimated_gross_margin_cents".into(),
        serde_json::json!(margin_microusd as f64 / 10_000.0),
    );
    if billed_cost_microusd > 0 {
        target.insert(
            "estimated_gross_margin_percent".into(),
            serde_json::json!(margin_microusd as f64 / billed_cost_microusd as f64 * 100.0),
        );
    }
}

#[allow(clippy::cast_precision_loss)]
pub(super) fn convert_metric(req: &UsageMetricRequest) -> (UsageMetric, f64) {
    match req {
        UsageMetricRequest::LlmTokens {
            provider,
            model,
            input_tokens,
            output_tokens,
        } => {
            let llm_provider = match provider.to_lowercase().as_str() {
                "anthropic" => LlmProvider::Anthropic,
                "openai" => LlmProvider::OpenAi,
                "google" => LlmProvider::Google,
                "xai" => LlmProvider::Xai,
                "moonshot" => LlmProvider::Moonshot,
                other => LlmProvider::Custom(other.to_string()),
            };

            // For simplicity, we'll create a combined metric
            // In practice, you might want separate events for input/output
            let total_tokens = input_tokens + output_tokens;
            (
                UsageMetric::LlmTokens {
                    provider: llm_provider,
                    model: model.clone(),
                    direction: if *output_tokens > *input_tokens {
                        TokenDirection::Output
                    } else {
                        TokenDirection::Input
                    },
                },
                total_tokens as f64,
            )
        }
        UsageMetricRequest::Compute {
            cpu_hours,
            memory_gb_hours,
        } => (
            UsageMetric::Compute {
                cpu_hours: *cpu_hours,
                memory_gb_hours: *memory_gb_hours,
            },
            *cpu_hours,
        ),
        UsageMetricRequest::ApiCalls { endpoint, count } => (
            UsageMetric::ApiCalls {
                endpoint: endpoint.clone(),
            },
            *count as f64,
        ),
    }
}

pub(super) fn format_usage_description(metric: &UsageMetricRequest, service: &str) -> String {
    match metric {
        UsageMetricRequest::LlmTokens {
            provider,
            model,
            input_tokens,
            output_tokens,
        } => {
            format!(
                "LLM usage: {provider} {model} ({input_tokens} input, {output_tokens} output tokens) via {service}"
            )
        }
        UsageMetricRequest::Compute {
            cpu_hours,
            memory_gb_hours,
        } => {
            format!(
                "Compute usage: {cpu_hours:.2} CPU-hours, {memory_gb_hours:.2} GB-hours via {service}"
            )
        }
        UsageMetricRequest::ApiCalls { endpoint, count } => {
            format!("API calls: {count} calls to {endpoint} via {service}")
        }
    }
}
