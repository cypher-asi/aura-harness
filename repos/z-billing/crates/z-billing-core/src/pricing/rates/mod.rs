//! The LLM rate cards `PricingConfig::default` starts from, one table per
//! provider. Rates are Z credits per million tokens at vendor/base prices
//! (1 Z credit = $0.01); the markup is applied when a cost is calculated.
//!
//! Each table lists groups of model IDs that share a price. The tables are
//! inserted in order, so a model ID listed twice takes its later price.

use std::collections::HashMap;

use super::{LlmPricing, ModelKey};

mod anthropic;
mod deepseek;
mod fireworks;
mod google;
mod moonshot;
mod openai;
mod xai;

/// One price for several model IDs of one provider.
pub(super) struct RateGroup {
    provider: &'static str,
    pricing: LlmPricing,
    models: &'static [&'static str],
}

/// A price of `input` and `output` credits per million tokens.
pub(super) const fn rate(input: i64, output: i64) -> LlmPricing {
    LlmPricing {
        input_credits_per_million: input,
        output_credits_per_million: output,
    }
}

/// A group of `provider`'s `models` at `pricing`.
pub(super) const fn group(
    provider: &'static str,
    pricing: LlmPricing,
    models: &'static [&'static str],
) -> RateGroup {
    RateGroup {
        provider,
        pricing,
        models,
    }
}

/// Every provider's table, in the order they are inserted.
const TABLES: [&[RateGroup]; 8] = [
    anthropic::RATES,
    openai::RATES,
    xai::RATES,
    google::RATES,
    deepseek::RATES,
    moonshot::RATES,
    fireworks::RATES,
    fireworks::MORE_RATES,
];

/// Insert every provider's rates into `llm_pricing`.
pub(super) fn insert_all(llm_pricing: &mut HashMap<ModelKey, LlmPricing>) {
    for group in TABLES.iter().flat_map(|table| table.iter()) {
        for model in group.models {
            llm_pricing.insert(ModelKey::new(group.provider, *model), group.pricing.clone());
        }
    }
}
