//! z-billing client for credit checks and usage reporting.

use serde::{Deserialize, Serialize};

mod client;
mod estimate;
mod rates;

pub use self::client::{check_credits, report_image_usage, report_usage};
pub use self::estimate::{cache_aware_cost_cents, estimate_usage_cost};

/// Response from POST /v1/usage/check.
#[derive(Debug, Deserialize)]
pub struct CheckBalanceResponse {
    pub sufficient: bool,
    pub balance_cents: i64,
    pub required_cents: i64,
}

/// Response from POST /v1/usage.
#[derive(Debug, Deserialize)]
pub struct UsageResponse {
    pub success: bool,
    pub balance_cents: i64,
    pub cost_cents: i64,
    pub transaction_id: String,
}

/// A flat-cost image (or video, or 3D model) generation to debit.
#[derive(Debug, Clone, Copy)]
pub struct ImageUsage<'a> {
    pub event_id: &'a str,
    pub user_id: &'a str,
    pub provider: &'a str,
    pub model: &'a str,
    pub cost_cents: i64,
}

/// LLM token usage to debit. `cost_cents`, when set, overrides z-billing's
/// own pricing; `metadata` is passed through as is.
#[derive(Debug, Clone)]
pub struct LlmUsage<'a> {
    pub event_id: &'a str,
    pub user_id: &'a str,
    pub provider: &'a str,
    pub model: &'a str,
    pub input_tokens: u64,
    pub output_tokens: u64,
    pub cost_cents: Option<i64>,
    pub metadata: Option<serde_json::Value>,
}

/// Usage metric for LLM tokens.
#[derive(Debug, Serialize)]
pub struct LlmMetric {
    #[serde(rename = "type")]
    pub metric_type: String,
    pub provider: String,
    pub model: String,
    pub input_tokens: u64,
    pub output_tokens: u64,
}

const DEFAULT_LLM_MARKUP_MULTIPLIER: f64 = 1.20;
const DEFAULT_LLM_MARKUP_BPS: u32 = 2_000;
const USD_TICKS_PER_CENT: f64 = 100_000_000.0;
const MICRO_USD_PER_CENT: f64 = 10_000.0;
const ANTHROPIC_WEB_SEARCH_CENTS_PER_REQUEST: f64 = 1.0;
const OPENAI_LONG_CONTEXT_THRESHOLD: u64 = 272_000;
const XAI_LONG_CONTEXT_THRESHOLD: u64 = 200_000;
const GOOGLE_LONG_CONTEXT_THRESHOLD: u64 = 200_000;

/// Versioned source identifier emitted with provider-cost estimates.
pub const PRICING_SOURCE: &str = "aura-gateway-static-2026-09-02";

/// Detailed provider usage used for cost estimation and billing overrides.
#[derive(Debug, Clone, Default)]
pub struct UsageCostInput {
    pub input_tokens: u64,
    pub output_tokens: u64,
    pub cache_creation_input_tokens: u64,
    pub cache_creation_5m_input_tokens: u64,
    pub cache_creation_1h_input_tokens: u64,
    pub cache_read_input_tokens: u64,
    pub web_search_requests: u64,
    pub web_fetch_requests: u64,
    pub code_execution_requests: u64,
    pub service_tier: Option<String>,
    pub inference_geo: Option<String>,
    pub speed: Option<String>,
}

/// Estimated provider cost before AURA's markup, plus the matching debit.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct UsageCostEstimate {
    /// Estimated provider cost in micro-USD ($0.000001).
    pub provider_cost_microusd: i64,
    /// User debit after applying AURA's standard markup and cent rounding.
    pub billed_cost_cents: i64,
    pub markup_bps: u32,
}

/// Convert provider-reported USD ticks into marked-up billing cents.
///
/// xAI reports exact request cost in `usage.cost_in_usd_ticks` where
/// 10,000,000,000 ticks = $1. Convert that to cents and apply the same LLM
/// markup used by model-table estimates.
pub fn marked_up_cost_cents_from_usd_ticks(ticks: u64) -> Option<i64> {
    if ticks == 0 {
        return None;
    }
    let cents = ticks as f64 / USD_TICKS_PER_CENT * DEFAULT_LLM_MARKUP_MULTIPLIER;
    let rounded = cents.round() as i64;
    Some(rounded.max(1))
}

/// Convert provider-reported USD ticks into micro-USD without AURA markup.
pub fn provider_cost_microusd_from_usd_ticks(ticks: u64) -> Option<i64> {
    if ticks == 0 {
        return None;
    }
    let micro_usd = ticks as f64 / (USD_TICKS_PER_CENT / MICRO_USD_PER_CENT);
    Some(micro_usd.round() as i64)
}

#[derive(Debug, Clone, Copy)]
struct CacheAwareRates {
    /// Rate for uncached input tokens (the prompt portion that is neither
    /// served from cache nor written to cache).
    new_input_cents_per_million: f64,
    /// Rate for tokens being written to cache. For providers that bill
    /// cache writes at the same rate as base input (OpenAI before GPT-5.6,
    /// DeepSeek, Fireworks), this equals `new_input_cents_per_million`.
    /// GPT-5.6 and Anthropic 5m ephemeral writes cost 1.25x base input.
    cache_write_input_cents_per_million: f64,
    /// Rate for tokens served from cache (always cheaper than base input).
    cache_read_input_cents_per_million: f64,
    output_cents_per_million: f64,
    /// Whether the provider's `input_tokens` field reports only the new
    /// (uncached) input portion (Anthropic), or the total request input
    /// including tokens served from cache (OpenAI/DeepSeek/Fireworks).
    input_tokens_is_new_only: bool,
}

#[cfg(test)]
mod tests;
