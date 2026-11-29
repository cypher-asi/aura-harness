//! Cache-aware usage cost estimation and pricing multipliers.

use super::rates::{
    anthropic_rates_on, deepseek_rates, fireworks_rates, google_rates, moonshot_rates,
    openai_rates, xai_rates,
};
use super::*;

/// Calculate a cache-aware cost override for providers whose raw usage has
/// more detail than z-billing's generic input/output metric.
pub fn cache_aware_cost_cents(
    provider: &str,
    model: &str,
    input_tokens: u64,
    output_tokens: u64,
    cache_creation_input_tokens: u64,
    cache_read_input_tokens: u64,
) -> Option<i64> {
    if cache_creation_input_tokens == 0 && cache_read_input_tokens == 0 {
        return None;
    }
    estimate_usage_cost(
        provider,
        model,
        &UsageCostInput {
            input_tokens,
            output_tokens,
            cache_creation_input_tokens,
            cache_read_input_tokens,
            ..UsageCostInput::default()
        },
    )
    .map(|estimate| estimate.billed_cost_cents)
}

/// Estimate provider list-price cost with micro-USD precision.
///
/// Anthropic's response includes details that the generic z-billing token
/// metric cannot represent: 5-minute vs 1-hour cache writes, cache reads,
/// server-side web searches, service tier, and inference geography. Keeping
/// this estimate separate from the rounded user debit makes margin analysis
/// meaningful even for sub-cent requests.
pub fn estimate_usage_cost(
    provider: &str,
    model: &str,
    usage: &UsageCostInput,
) -> Option<UsageCostEstimate> {
    estimate_usage_cost_on(provider, model, usage, chrono::Utc::now().date_naive())
}

pub(super) fn estimate_usage_cost_on(
    provider: &str,
    model: &str,
    usage: &UsageCostInput,
    date: chrono::NaiveDate,
) -> Option<UsageCostEstimate> {
    let rates = cache_aware_rates_on(provider, model, date)?;

    let cache_creation_split = usage
        .cache_creation_5m_input_tokens
        .saturating_add(usage.cache_creation_1h_input_tokens);
    let legacy_5m_tokens = usage
        .cache_creation_input_tokens
        .saturating_sub(cache_creation_split);
    let cache_creation_5m_tokens = usage
        .cache_creation_5m_input_tokens
        .saturating_add(legacy_5m_tokens);
    let cache_creation_tokens =
        cache_creation_5m_tokens.saturating_add(usage.cache_creation_1h_input_tokens);

    let new_input_tokens = if rates.input_tokens_is_new_only {
        usage.input_tokens
    } else {
        usage
            .input_tokens
            .saturating_sub(cache_creation_tokens.saturating_add(usage.cache_read_input_tokens))
    };
    let (context_input_multiplier, context_output_multiplier) =
        long_context_multipliers(provider, model, usage.input_tokens);
    let service_tier_multiplier =
        openai_service_tier_multiplier(provider, model, usage.service_tier.as_deref());
    let input_multiplier = context_input_multiplier * service_tier_multiplier;
    let output_multiplier = context_output_multiplier * service_tier_multiplier;
    let speed_multiplier = anthropic_fast_mode_multiplier(provider, model, usage.speed.as_deref());

    let geo_multiplier = if provider == "anthropic"
        && usage.inference_geo.as_deref() == Some("us")
        && anthropic_supports_us_geo_pricing(model)
    {
        1.10
    } else {
        1.0
    };
    let cache_write_1h_rate = if provider == "anthropic" {
        rates.new_input_cents_per_million * 2.0
    } else {
        rates.cache_write_input_cents_per_million
    };

    let token_cents = ((new_input_tokens as f64
        * rates.new_input_cents_per_million
        * input_multiplier
        * speed_multiplier)
        + (cache_creation_5m_tokens as f64
            * rates.cache_write_input_cents_per_million
            * input_multiplier
            * speed_multiplier)
        + (usage.cache_creation_1h_input_tokens as f64
            * cache_write_1h_rate
            * input_multiplier
            * speed_multiplier)
        + (usage.cache_read_input_tokens as f64
            * rates.cache_read_input_cents_per_million
            * input_multiplier
            * speed_multiplier)
        + (usage.output_tokens as f64
            * rates.output_cents_per_million
            * output_multiplier
            * speed_multiplier))
        * geo_multiplier
        / 1_000_000.0;
    let server_tool_cents = if provider == "anthropic" {
        usage.web_search_requests as f64 * ANTHROPIC_WEB_SEARCH_CENTS_PER_REQUEST
    } else {
        0.0
    };
    let provider_cents = token_cents + server_tool_cents;
    let provider_cost_microusd = (provider_cents * MICRO_USD_PER_CENT).round() as i64;
    let rounded = (provider_cents * DEFAULT_LLM_MARKUP_MULTIPLIER).round() as i64;
    let has_billable_usage = usage.input_tokens > 0
        || usage.output_tokens > 0
        || cache_creation_tokens > 0
        || usage.cache_read_input_tokens > 0
        || usage.web_search_requests > 0;
    let billed_cost_cents = if rounded == 0 && has_billable_usage {
        1
    } else {
        rounded
    };

    Some(UsageCostEstimate {
        provider_cost_microusd,
        billed_cost_cents,
        markup_bps: DEFAULT_LLM_MARKUP_BPS,
    })
}

fn anthropic_fast_mode_multiplier(provider: &str, model: &str, speed: Option<&str>) -> f64 {
    if provider != "anthropic" || speed != Some("fast") {
        return 1.0;
    }
    let model = model.strip_prefix("anthropic/").unwrap_or(model);
    match model {
        "claude-opus-5-5" | "aura-claude-opus-5-5" => 2.0,
        "claude-opus-5" | "aura-claude-opus-5" => 2.0,
        "claude-opus-4-8" | "aura-claude-opus-4-8" => 2.0,
        _ => 1.0,
    }
}

pub(super) fn long_context_multipliers(
    provider: &str,
    model: &str,
    input_tokens: u64,
) -> (f64, f64) {
    let model = model
        .strip_prefix("openai/")
        .or_else(|| model.strip_prefix("xai/"))
        .or_else(|| model.strip_prefix("grok/"))
        .or_else(|| model.strip_prefix("google/"))
        .unwrap_or(model);
    let openai_long = provider == "openai"
        && input_tokens > OPENAI_LONG_CONTEXT_THRESHOLD
        && (matches!(
            model,
            "aura-gpt-5-4" | "gpt-5.4" | "aura-gpt-5-5" | "gpt-5.5"
        ) || model.starts_with("aura-gpt-5-6-")
            || model.starts_with("gpt-5.6")
            || model.starts_with("aura-gpt-6-")
            || model.starts_with("gpt-6"));
    let xai_long = provider == "xai"
        && input_tokens >= XAI_LONG_CONTEXT_THRESHOLD
        && (matches!(
            model,
            "aura-grok-4-7"
                | "grok-4.7"
                | "aura-grok-4-6"
                | "grok-4.6"
                | "aura-grok-4-5"
                | "grok-4.5"
                | "aura-grok-4-3"
                | "grok-4.3"
        ) || matches!(
            model,
            "aura-grok-build-0-1"
                | "grok-build-0.1"
                | "grok-code-fast"
                | "grok-code-fast-1"
                | "grok-code-fast-1-0825"
        ));
    let google_long = provider == "google"
        && input_tokens > GOOGLE_LONG_CONTEXT_THRESHOLD
        && matches!(
            model,
            "aura-gemini-3-1-pro"
                | "gemini-3.1-pro-preview"
                | "aura-gemini-2-5-pro"
                | "gemini-2.5-pro"
        );
    if xai_long {
        (2.0, 2.0)
    } else if openai_long || google_long {
        (2.0, 1.5)
    } else {
        (1.0, 1.0)
    }
}

pub(super) fn openai_service_tier_multiplier(
    provider: &str,
    model: &str,
    service_tier: Option<&str>,
) -> f64 {
    if provider != "openai" || !matches!(service_tier, Some("priority") | Some("fast")) {
        return 1.0;
    }
    let model = model.strip_prefix("openai/").unwrap_or(model);
    if matches!(model, "aura-gpt-5-5" | "gpt-5.5") {
        2.5
    } else if model.starts_with("gpt-6")
        || model.starts_with("aura-gpt-6-")
        || model.starts_with("gpt-5.6")
        || model.starts_with("aura-gpt-5-6-")
        || matches!(
            model,
            "aura-gpt-5-4" | "gpt-5.4" | "aura-gpt-5-4-mini" | "gpt-5.4-mini"
        )
    {
        2.0
    } else {
        1.0
    }
}

fn anthropic_supports_us_geo_pricing(model: &str) -> bool {
    let model = model.strip_prefix("anthropic/").unwrap_or(model);
    !matches!(
        model,
        "claude-haiku-4-5" | "claude-haiku-4-5-20251001" | "aura-claude-haiku-4-5"
    )
}

fn cache_aware_rates_on(
    provider: &str,
    model: &str,
    date: chrono::NaiveDate,
) -> Option<CacheAwareRates> {
    match provider {
        "anthropic" => anthropic_rates_on(model, date),
        "deepseek" => deepseek_rates(model),
        "openai" => openai_rates(model),
        "xai" => xai_rates(model),
        "moonshot" => moonshot_rates(model),
        "fireworks" => fireworks_rates(model),
        "google" => google_rates(model),
        _ => None,
    }
}
