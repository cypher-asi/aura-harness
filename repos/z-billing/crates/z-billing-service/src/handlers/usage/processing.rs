//! Pricing a usage request, and describing it for the ledger and
//! analytics. Pure functions.

use z_billing_core::{LlmProvider, TokenDirection, UsageMetric};

use super::{UsageMetricRequest, UsageRequest, API_CALLS_PER_CREDIT};

/// The cost of a usage metric in cents, from the pricing config.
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
            // 1 credit per `API_CALLS_PER_CREDIT` calls, at least 1.
            i64::try_from(count / API_CALLS_PER_CREDIT)
                .unwrap_or(i64::MAX)
                .max(1)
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

/// Copy aura-gateway's cost telemetry from the usage metadata into the
/// analytics properties, with the gross margin it implies.
///
/// Cost telemetry is a trusted contract with aura-gateway. Do not flatten
/// arbitrary service metadata into Mixpanel, where it could create an
/// unbounded property schema or spoof financial metrics.
pub(super) fn append_cost_observability_properties(
    props: &mut serde_json::Value,
    metadata: &serde_json::Value,
    billed_cost_cents: i64,
    service_name: &str,
) {
    if service_name != "aura-gateway" {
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
    copy_cost_fields(target, metadata, cost);
    let Some(provider_cost_microusd) = cost
        .get("estimated_provider_cost_microusd")
        .and_then(serde_json::Value::as_i64)
        .filter(|value| *value >= 0)
    else {
        return;
    };
    insert_margin(target, billed_cost_cents, provider_cost_microusd);
}

type Props = serde_json::Map<String, serde_json::Value>;

/// The string and integer telemetry fields, copied as they are.
fn copy_cost_fields(target: &mut Props, metadata: &serde_json::Value, cost: &Props) {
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
}

/// The provider cost and the gross margin of the billed cost over it.
#[allow(
    clippy::cast_precision_loss,
    reason = "analytics values; micro-dollars stay far below 2^52"
)]
fn insert_margin(target: &mut Props, billed_cost_cents: i64, provider_cost_microusd: i64) {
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

/// The stored metric and its quantity for a usage request.
#[allow(
    clippy::cast_precision_loss,
    reason = "token and call counts stay far below 2^52"
)]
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
