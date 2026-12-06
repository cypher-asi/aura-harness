//! The LLM rate cards `PricingConfig::default` starts from, one function
//! per provider. Rates are Z credits per million tokens at vendor/base
//! prices (1 Z credit = $0.01); the markup is applied when a cost is
//! calculated.

use std::collections::HashMap;

use super::{LlmPricing, ModelKey};

mod anthropic;
mod deepseek;
mod fireworks;
mod google;
mod moonshot;
mod openai;
mod xai;

/// Insert every provider's rates into `llm_pricing`, in the order the
/// table was written in.
pub(super) fn insert_all(llm_pricing: &mut HashMap<ModelKey, LlmPricing>) {
    anthropic::insert_anthropic(llm_pricing);
    openai::insert_openai(llm_pricing);
    xai::insert_xai(llm_pricing);
    google::insert_google(llm_pricing);
    deepseek::insert_deepseek(llm_pricing);
    moonshot::insert_moonshot(llm_pricing);
    fireworks::insert_fireworks(llm_pricing);
    fireworks::insert_fireworks_more(llm_pricing);
}
