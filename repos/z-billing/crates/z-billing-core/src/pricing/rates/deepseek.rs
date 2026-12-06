//! The deepseek rate cards.

use std::collections::HashMap;

use crate::pricing::{LlmPricing, ModelKey};

/// `DeepSeek` models, direct and hosted by Fireworks.
pub(super) fn insert_deepseek(llm_pricing: &mut HashMap<ModelKey, LlmPricing>) {
    // DeepSeek direct API models at cache-miss/base input rates. Callers can
    // send cost_cents when DeepSeek returns cache hit/miss token details.
    // The direct Pro input rate is $0.435/M; the integer Z-credit fallback
    // rounds that to 44 cents. aura-router reports exact cache-aware cost.
    let deepseek_v4_pro_direct_pricing = LlmPricing {
        input_credits_per_million: 44,
        output_credits_per_million: 87,
    };
    let deepseek_v4_flash_direct_pricing = LlmPricing {
        input_credits_per_million: 14,
        output_credits_per_million: 28,
    };
    llm_pricing.insert(
        ModelKey::new("deepseek", "aura-deepseek-v4-pro"),
        deepseek_v4_pro_direct_pricing.clone(),
    );
    llm_pricing.insert(
        ModelKey::new("deepseek", "deepseek-v4-pro"),
        deepseek_v4_pro_direct_pricing.clone(),
    );
    llm_pricing.insert(
        ModelKey::new("deepseek", "deepseek/deepseek-v4-pro"),
        deepseek_v4_pro_direct_pricing,
    );
    llm_pricing.insert(
        ModelKey::new("deepseek", "aura-deepseek-v4-flash"),
        deepseek_v4_flash_direct_pricing.clone(),
    );
    llm_pricing.insert(
        ModelKey::new("deepseek", "deepseek-v4-flash"),
        deepseek_v4_flash_direct_pricing.clone(),
    );
    llm_pricing.insert(
        ModelKey::new("deepseek", "deepseek/deepseek-v4-flash"),
        deepseek_v4_flash_direct_pricing.clone(),
    );
    llm_pricing.insert(
        ModelKey::new("deepseek", "deepseek-chat"),
        deepseek_v4_flash_direct_pricing.clone(),
    );
    llm_pricing.insert(
        ModelKey::new("deepseek", "deepseek-reasoner"),
        deepseek_v4_flash_direct_pricing,
    );

    // Aura's DeepSeek V4 aliases are hosted by Fireworks at its published
    // serverless rates, which differ from DeepSeek's direct Pro price.
    let deepseek_v4_pro_fireworks_pricing = LlmPricing {
        input_credits_per_million: 174,
        output_credits_per_million: 348,
    };
    let deepseek_v4_flash_fireworks_pricing = LlmPricing {
        input_credits_per_million: 14,
        output_credits_per_million: 28,
    };
    llm_pricing.insert(
        ModelKey::new("fireworks", "aura-deepseek-v4-pro"),
        deepseek_v4_pro_fireworks_pricing.clone(),
    );
    llm_pricing.insert(
        ModelKey::new("fireworks", "accounts/fireworks/models/deepseek-v4-pro"),
        deepseek_v4_pro_fireworks_pricing.clone(),
    );
    llm_pricing.insert(
        ModelKey::new("fireworks", "aura-deepseek-v4-flash"),
        deepseek_v4_flash_fireworks_pricing.clone(),
    );
    llm_pricing.insert(
        ModelKey::new("fireworks", "accounts/fireworks/models/deepseek-v4-flash"),
        deepseek_v4_flash_fireworks_pricing.clone(),
    );
    // Compatibility for older routers that attributed Aura aliases to the
    // model maker rather than their actual Fireworks host.
    llm_pricing.insert(
        ModelKey::new("deepseek", "aura-deepseek-v4-pro"),
        deepseek_v4_pro_fireworks_pricing,
    );
    llm_pricing.insert(
        ModelKey::new("deepseek", "aura-deepseek-v4-flash"),
        deepseek_v4_flash_fireworks_pricing,
    );
}
