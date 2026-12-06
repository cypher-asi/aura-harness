//! The xai rate cards.

use std::collections::HashMap;

use crate::pricing::{LlmPricing, ModelKey};

/// xAI Grok models.
pub(super) fn insert_xai(llm_pricing: &mut HashMap<ModelKey, LlmPricing>) {
    // xAI Grok chat models at vendor/base rates. Cache-aware usage can be
    // reported with precomputed cost_cents by aura-router; these base rates
    // cover quotes, reserves, and fallback usage calculation.
    let grok_4_7_pricing = LlmPricing {
        input_credits_per_million: 200,
        output_credits_per_million: 600,
    };
    for model in ["aura-grok-4-7", "grok-4.7", "xai/grok-4.7"] {
        llm_pricing.insert(ModelKey::new("xai", model), grok_4_7_pricing.clone());
    }
    let grok_4_6_pricing = LlmPricing {
        input_credits_per_million: 200,
        output_credits_per_million: 600,
    };
    for model in ["aura-grok-4-6", "grok-4.6", "xai/grok-4.6"] {
        llm_pricing.insert(ModelKey::new("xai", model), grok_4_6_pricing.clone());
    }
    let grok_4_5_pricing = LlmPricing {
        input_credits_per_million: 200,
        output_credits_per_million: 600,
    };
    for model in ["aura-grok-4-5", "grok-4.5", "xai/grok-4.5"] {
        llm_pricing.insert(ModelKey::new("xai", model), grok_4_5_pricing.clone());
    }
    let grok_4_3_pricing = LlmPricing {
        input_credits_per_million: 125,
        output_credits_per_million: 250,
    };
    for model in ["aura-grok-4-3", "grok-4.3", "xai/grok-4.3"] {
        llm_pricing.insert(ModelKey::new("xai", model), grok_4_3_pricing.clone());
    }
    let grok_build_pricing = LlmPricing {
        input_credits_per_million: 100,
        output_credits_per_million: 200,
    };
    for model in [
        "aura-grok-build-0-1",
        "grok-build-0.1",
        "xai/grok-build-0.1",
        "grok-code-fast",
        "xai/grok-code-fast",
        "grok-code-fast-1",
        "xai/grok-code-fast-1",
        "grok-code-fast-1-0825",
        "xai/grok-code-fast-1-0825",
    ] {
        llm_pricing.insert(ModelKey::new("xai", model), grok_build_pricing.clone());
    }
}
