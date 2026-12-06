//! The moonshot rate cards.

use std::collections::HashMap;

use crate::pricing::{LlmPricing, ModelKey};

/// Moonshot Kimi K3, direct.
pub(super) fn insert_moonshot(llm_pricing: &mut HashMap<ModelKey, LlmPricing>) {
    // Moonshot Kimi K3 direct API pricing. Cache-aware requests carry an
    // explicit cost override from aura-router; these base rates cover
    // balance checks, reserves, and non-cached fallback calculation.
    let kimi_k3_pricing = LlmPricing {
        input_credits_per_million: 300,
        output_credits_per_million: 1500,
    };
    for model in ["aura-kimi-k3", "kimi-k3", "moonshot/kimi-k3"] {
        llm_pricing.insert(ModelKey::new("moonshot", model), kimi_k3_pricing.clone());
    }
}
