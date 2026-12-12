//! Pricing configuration for z-billing.
//!
//! This module defines pricing for compute resources and LLM models.

use crate::account::Plan;
use serde::{Deserialize, Serialize};
use std::collections::HashMap;

mod rates;

const OPENAI_LONG_CONTEXT_THRESHOLD: u64 = 272_000;
const XAI_LONG_CONTEXT_THRESHOLD: u64 = 200_000;
const GOOGLE_LONG_CONTEXT_THRESHOLD: u64 = 200_000;

fn is_sonnet_5_model(model: &str) -> bool {
    matches!(
        model.strip_prefix("anthropic/").unwrap_or(model),
        "claude-sonnet-5" | "aura-claude-sonnet-5"
    )
}

/// Claude Sonnet 5's price ($2 in, $10 out per 1M tokens).
pub(crate) const SONNET_5_PRICING: LlmPricing = LlmPricing {
    input_credits_per_million: 200,
    output_credits_per_million: 1000,
};

/// Claude Sonnet 5's price on `date`; it hasn't changed with the date yet.
pub(crate) fn sonnet_5_pricing_on(_date: chrono::NaiveDate) -> LlmPricing {
    SONNET_5_PRICING
}

/// Pricing configuration for all billable resources.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PricingConfig {
    /// Z Credit exchange rate in USD (0.01 = 1 Z Credit = $0.01).
    pub z_credit_rate_usd: f64,

    /// Cost per CPU hour in Z Credits.
    pub cpu_hour_credits: i64,

    /// Cost per GB-hour of memory in Z Credits.
    pub memory_gb_hour_credits: i64,

    /// LLM pricing by provider and model.
    pub llm_pricing: HashMap<ModelKey, LlmPricing>,

    /// Default LLM pricing for unknown models.
    pub default_llm_pricing: LlmPricing,
}

impl Default for PricingConfig {
    fn default() -> Self {
        let mut llm_pricing = HashMap::new();
        rates::insert_all(&mut llm_pricing);

        Self {
            z_credit_rate_usd: 0.01,
            cpu_hour_credits: 6,       // $0.06 per CPU hour
            memory_gb_hour_credits: 2, // $0.02 per GB-hour
            llm_pricing,
            default_llm_pricing: LlmPricing {
                input_credits_per_million: 100,  // Default $1.00 per 1M
                output_credits_per_million: 300, // Default $3.00 per 1M
            },
        }
    }
}

impl PricingConfig {
    fn llm_markup_percent(_is_zero_pro_user: bool) -> i64 {
        20
    }

    fn marked_up_llm_pricing(pricing: &LlmPricing, is_zero_pro_user: bool) -> LlmPricing {
        let markup_percent = Self::llm_markup_percent(is_zero_pro_user);
        LlmPricing {
            input_credits_per_million: (pricing.input_credits_per_million * (100 + markup_percent)
                + 50)
                / 100,
            output_credits_per_million: (pricing.output_credits_per_million
                * (100 + markup_percent)
                + 50)
                / 100,
        }
    }

    fn llm_pricing_for_usage(&self, provider: &str, model: &str, input_tokens: u64) -> LlmPricing {
        let key = ModelKey::new(provider, model);
        let mut pricing = self
            .llm_pricing
            .get(&key)
            .unwrap_or(&self.default_llm_pricing)
            .clone();

        // Anthropic made Sonnet 5's original $2/$10 launch pricing permanent.
        if provider.eq_ignore_ascii_case("anthropic") && is_sonnet_5_model(model) {
            pricing = sonnet_5_pricing_on(chrono::Utc::now().date_naive());
        }

        let normalized_model = model
            .strip_prefix("openai/")
            .or_else(|| model.strip_prefix("xai/"))
            .or_else(|| model.strip_prefix("google/"))
            .unwrap_or(model);
        let openai_long = provider.eq_ignore_ascii_case("openai")
            && input_tokens > OPENAI_LONG_CONTEXT_THRESHOLD
            && (matches!(
                normalized_model,
                "gpt-5.4" | "gpt-5.5" | "aura-gpt-5-4" | "aura-gpt-5-5"
            ) || normalized_model.starts_with("gpt-5.6")
                || normalized_model.starts_with("aura-gpt-5-6-")
                || normalized_model.starts_with("gpt-6")
                || normalized_model.starts_with("aura-gpt-6-"));
        let xai_long = provider.eq_ignore_ascii_case("xai")
            && input_tokens >= XAI_LONG_CONTEXT_THRESHOLD
            && (normalized_model.starts_with("grok-")
                || normalized_model.starts_with("aura-grok-"));
        let google_long = provider.eq_ignore_ascii_case("google")
            && input_tokens > GOOGLE_LONG_CONTEXT_THRESHOLD
            && matches!(
                normalized_model,
                "aura-gemini-3-1-pro"
                    | "gemini-3.1-pro-preview"
                    | "aura-gemini-2-5-pro"
                    | "gemini-2.5-pro"
            );
        if openai_long || google_long || xai_long {
            pricing.input_credits_per_million = pricing.input_credits_per_million.saturating_mul(2);
            pricing.output_credits_per_million = if xai_long {
                pricing.output_credits_per_million.saturating_mul(2)
            } else {
                pricing.output_credits_per_million.saturating_mul(3) / 2
            };
        }
        pricing
    }

    /// Calculate the cost in cents for LLM token usage.
    ///
    /// Minimum cost is 1 credit for any non-zero usage.
    #[must_use]
    pub fn calculate_llm_cost(
        &self,
        provider: &str,
        model: &str,
        input_tokens: u64,
        output_tokens: u64,
    ) -> i64 {
        let pricing = self.llm_pricing_for_usage(provider, model, input_tokens);

        let input_cost = (i64::try_from(input_tokens).unwrap_or(i64::MAX)
            * pricing.input_credits_per_million)
            / 1_000_000;
        let output_cost = (i64::try_from(output_tokens).unwrap_or(i64::MAX)
            * pricing.output_credits_per_million)
            / 1_000_000;

        let total = input_cost + output_cost;

        // Minimum 1 credit for any non-zero usage
        if total == 0 && (input_tokens > 0 || output_tokens > 0) {
            1
        } else {
            total
        }
    }

    /// Calculate the cost in cents for LLM token usage after applying the ZERO Pro markup.
    #[must_use]
    pub fn calculate_llm_cost_for_zero_pro_user(
        &self,
        provider: &str,
        model: &str,
        input_tokens: u64,
        output_tokens: u64,
        is_zero_pro_user: bool,
    ) -> i64 {
        let pricing = self.llm_pricing_for_usage(provider, model, input_tokens);
        let marked_up_pricing = Self::marked_up_llm_pricing(&pricing, is_zero_pro_user);

        let input_cost = (i64::try_from(input_tokens).unwrap_or(i64::MAX)
            * marked_up_pricing.input_credits_per_million)
            / 1_000_000;
        let output_cost = (i64::try_from(output_tokens).unwrap_or(i64::MAX)
            * marked_up_pricing.output_credits_per_million)
            / 1_000_000;
        let total = input_cost + output_cost;

        if total == 0 && (input_tokens > 0 || output_tokens > 0) {
            1
        } else {
            total
        }
    }

    /// Legacy billing-plan wrapper. Billing plans no longer affect LLM markup;
    /// prefer `calculate_llm_cost_for_zero_pro_user` for usage billing.
    #[must_use]
    pub fn calculate_llm_cost_for_plan(
        &self,
        provider: &str,
        model: &str,
        input_tokens: u64,
        output_tokens: u64,
        _plan: &Plan,
    ) -> i64 {
        self.calculate_llm_cost_for_zero_pro_user(
            provider,
            model,
            input_tokens,
            output_tokens,
            false,
        )
    }

    /// Calculate the minimum balance reserve in cents for starting a short text turn.
    ///
    /// The reserve assumes a short turn of roughly 2k input + 1k output tokens.
    #[must_use]
    pub fn minimum_llm_reserve_cents(&self, provider: &str, model: &str) -> i64 {
        self.minimum_llm_reserve_cents_for_zero_pro_user(provider, model, false)
    }

    /// Calculate the minimum balance reserve in cents for starting a short text turn,
    /// taking the user's ZERO Pro markup into account.
    #[must_use]
    pub fn minimum_llm_reserve_cents_for_zero_pro_user(
        &self,
        provider: &str,
        model: &str,
        is_zero_pro_user: bool,
    ) -> i64 {
        let key = ModelKey::new(provider, model);
        let pricing = self
            .llm_pricing
            .get(&key)
            .unwrap_or(&self.default_llm_pricing);
        let marked_up_pricing = Self::marked_up_llm_pricing(pricing, is_zero_pro_user);

        let reserve_numerator = 2_000_i64 * marked_up_pricing.input_credits_per_million
            + 1_000_i64 * marked_up_pricing.output_credits_per_million;
        ((reserve_numerator + 999_999) / 1_000_000).max(1)
    }

    /// Legacy billing-plan wrapper. Billing plans no longer affect LLM markup;
    /// prefer `minimum_llm_reserve_cents_for_zero_pro_user` for usage billing.
    #[must_use]
    pub fn minimum_llm_reserve_cents_for_plan(
        &self,
        provider: &str,
        model: &str,
        _plan: &Plan,
    ) -> i64 {
        self.minimum_llm_reserve_cents_for_zero_pro_user(provider, model, false)
    }

    /// Calculate the cost in cents for compute usage.
    #[must_use]
    #[allow(clippy::cast_precision_loss, clippy::cast_possible_truncation)]
    pub fn calculate_compute_cost(&self, cpu_hours: f64, memory_gb_hours: f64) -> i64 {
        let cpu_cost = (cpu_hours * self.cpu_hour_credits as f64).round() as i64;
        let memory_cost = (memory_gb_hours * self.memory_gb_hour_credits as f64).round() as i64;

        let total = cpu_cost + memory_cost;

        // Minimum 1 credit for any non-zero usage
        if total == 0 && (cpu_hours > 0.0 || memory_gb_hours > 0.0) {
            1
        } else {
            total
        }
    }

    /// Convert USD to Z Credits.
    #[must_use]
    #[allow(clippy::cast_possible_truncation)]
    pub fn usd_to_credits(&self, usd: f64) -> i64 {
        (usd / self.z_credit_rate_usd).round() as i64
    }

    /// Convert Z Credits to USD.
    #[must_use]
    #[allow(clippy::cast_precision_loss)]
    pub fn credits_to_usd(&self, credits: i64) -> f64 {
        credits as f64 * self.z_credit_rate_usd
    }
}

/// Key for looking up LLM model pricing.
#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct ModelKey {
    /// Provider name (e.g., "anthropic", "openai", "moonshot").
    pub provider: String,
    /// Model name (e.g., "claude-3-5-sonnet", "gpt-4-turbo").
    pub model: String,
}

impl ModelKey {
    /// Create a new model key.
    #[must_use]
    pub fn new(provider: impl Into<String>, model: impl Into<String>) -> Self {
        Self {
            provider: provider.into(),
            model: model.into(),
        }
    }
}

/// Pricing for an LLM model.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct LlmPricing {
    /// Credits per 1 million input tokens.
    pub input_credits_per_million: i64,
    /// Credits per 1 million output tokens.
    pub output_credits_per_million: i64,
}

/// The company that *makes* a model (its research lab / vendor).
///
/// Deliberately distinct from the host provider used as the [`ModelKey`]
/// `provider` (e.g. `DeepSeek`, Qwen, `MiniMax` and GLM are all billed under
/// the `"fireworks"` host yet are made by four different companies). This
/// lets usage be attributed to who built a model independently of where
/// it is served.
///
/// The display strings returned by [`Maker::display_name`] are the
/// canonical company labels and MUST stay in sync with aura-os
/// `MODEL_VENDOR_LABELS` (`interface/src/constants/models.ts`) and the
/// aura-gateway `Maker` enum. These three repos share no code, so the set
/// is duplicated and kept aligned by hand.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Maker {
    /// Anthropic (Claude).
    Anthropic,
    /// `OpenAI` (GPT, o-series, GPT-OSS).
    OpenAi,
    /// Google (Gemini, Gemma).
    Google,
    /// xAI (Grok).
    Xai,
    /// `DeepSeek` AI.
    DeepSeek,
    /// Moonshot AI (Kimi).
    Moonshot,
    /// `MiniMax`.
    MiniMax,
    /// Z.ai / Zhipu AI (GLM).
    Zai,
    /// Alibaba Cloud (Qwen / Tongyi).
    Alibaba,
}

impl Maker {
    /// Human-facing company name.
    #[must_use]
    pub fn display_name(&self) -> &'static str {
        match self {
            Maker::Anthropic => "Anthropic",
            Maker::OpenAi => "OpenAI",
            Maker::Google => "Google",
            Maker::Xai => "xAI",
            Maker::DeepSeek => "DeepSeek AI",
            Maker::Moonshot => "Moonshot AI",
            Maker::MiniMax => "MiniMax",
            Maker::Zai => "Z.ai",
            Maker::Alibaba => "Alibaba Cloud",
        }
    }
}

/// Resolve a model name to the company that makes it.
///
/// Accepts both Aura aliases (`aura-…`) and raw upstream names, including
/// Fireworks-hosted `accounts/<org>/models/<name>` paths (whose host says
/// nothing about who built the model). Returns `None` for unrecognized
/// models.
#[must_use]
pub fn maker_for_model(model: &str) -> Option<Maker> {
    // Reduce Fireworks-style "accounts/<org>/models/<name>" paths to the
    // bare model name, then drop the Aura alias prefix, so the checks below
    // match on the model family rather than the host or alias namespace.
    let name = model.rsplit('/').next().unwrap_or(model);
    let name = name.strip_prefix("aura-").unwrap_or(name);
    let maker = if name.contains("claude") {
        Maker::Anthropic
    } else if name.starts_with("gpt")
        || name.starts_with("o1")
        || name.starts_with("o3")
        || name.starts_with("o4")
        || name.starts_with("codex")
        || name.contains("oss")
    {
        Maker::OpenAi
    } else if name.contains("gemini") || name.contains("gemma") {
        Maker::Google
    } else if name.contains("grok") {
        Maker::Xai
    } else if name.contains("deepseek") {
        Maker::DeepSeek
    } else if name.contains("kimi") {
        Maker::Moonshot
    } else if name.contains("minimax") {
        Maker::MiniMax
    } else if name.contains("glm") {
        Maker::Zai
    } else if name.contains("qwen") {
        Maker::Alibaba
    } else {
        return None;
    };
    Some(maker)
}

#[cfg(test)]
mod tests;
