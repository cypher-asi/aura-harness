//! The anthropic rate cards.

use std::collections::HashMap;

use crate::pricing::{sonnet_5_pricing_on, LlmPricing, ModelKey};

/// Anthropic Claude models, current and legacy IDs.
#[allow(
    clippy::too_many_lines,
    reason = "a rate table: one insert per model ID"
)]
pub(super) fn insert_anthropic(llm_pricing: &mut HashMap<ModelKey, LlmPricing>) {
    // Anthropic models — current (Claude 4.x) at vendor/base rates
    let sonnet_pricing = LlmPricing {
        input_credits_per_million: 300,   // $3.00 per 1M input tokens
        output_credits_per_million: 1500, // $15.00 per 1M output tokens
    };
    let sonnet_5_pricing = sonnet_5_pricing_on(chrono::Utc::now().date_naive());
    let opus_pricing = LlmPricing {
        input_credits_per_million: 500,   // $5.00 per 1M
        output_credits_per_million: 2500, // $25.00 per 1M
    };
    let opus_5_5_pricing = LlmPricing {
        input_credits_per_million: 400,   // $4.00 per 1M
        output_credits_per_million: 2000, // $20.00 per 1M
    };
    let fable_pricing = LlmPricing {
        input_credits_per_million: 1000,  // $10.00 per 1M
        output_credits_per_million: 5000, // $50.00 per 1M
    };
    let haiku_pricing = LlmPricing {
        input_credits_per_million: 100,  // $1.00 per 1M
        output_credits_per_million: 500, // $5.00 per 1M
    };

    // Current model IDs
    llm_pricing.insert(
        ModelKey::new("anthropic", "claude-sonnet-4-6"),
        sonnet_pricing.clone(),
    );
    llm_pricing.insert(
        ModelKey::new("anthropic", "claude-sonnet-5"),
        sonnet_5_pricing.clone(),
    );
    llm_pricing.insert(
        ModelKey::new("anthropic", "aura-claude-sonnet-5"),
        sonnet_5_pricing,
    );
    for model in [
        "claude-fable-5-1",
        "aura-claude-fable-5-1",
        "claude-mythos-5-1",
        "aura-claude-mythos-5-1",
    ] {
        llm_pricing.insert(ModelKey::new("anthropic", model), fable_pricing.clone());
    }
    llm_pricing.insert(
        ModelKey::new("anthropic", "claude-fable-5"),
        fable_pricing.clone(),
    );
    llm_pricing.insert(
        ModelKey::new("anthropic", "aura-claude-fable-5"),
        fable_pricing,
    );
    llm_pricing.insert(
        ModelKey::new("anthropic", "claude-opus-5-5"),
        opus_5_5_pricing.clone(),
    );
    llm_pricing.insert(
        ModelKey::new("anthropic", "aura-claude-opus-5-5"),
        opus_5_5_pricing,
    );
    llm_pricing.insert(
        ModelKey::new("anthropic", "claude-opus-5"),
        opus_pricing.clone(),
    );
    llm_pricing.insert(
        ModelKey::new("anthropic", "claude-opus-4-6"),
        opus_pricing.clone(),
    );
    llm_pricing.insert(
        ModelKey::new("anthropic", "claude-opus-4-7"),
        opus_pricing.clone(),
    );
    llm_pricing.insert(
        ModelKey::new("anthropic", "claude-opus-4-8"),
        opus_pricing.clone(),
    );
    llm_pricing.insert(
        ModelKey::new("anthropic", "claude-haiku-4-5-20251001"),
        haiku_pricing.clone(),
    );
    llm_pricing.insert(
        ModelKey::new("anthropic", "claude-haiku-4-5"),
        haiku_pricing.clone(),
    );
    llm_pricing.insert(
        ModelKey::new("anthropic", "aura-claude-opus-4-7"),
        opus_pricing.clone(),
    );
    llm_pricing.insert(
        ModelKey::new("anthropic", "aura-claude-opus-4-8"),
        opus_pricing.clone(),
    );
    llm_pricing.insert(
        ModelKey::new("anthropic", "aura-claude-opus-5"),
        opus_pricing.clone(),
    );
    llm_pricing.insert(
        ModelKey::new("anthropic", "aura-claude-opus-4-6"),
        opus_pricing.clone(),
    );
    llm_pricing.insert(
        ModelKey::new("anthropic", "aura-claude-sonnet-4-6"),
        sonnet_pricing.clone(),
    );
    llm_pricing.insert(
        ModelKey::new("anthropic", "aura-claude-haiku-4-5"),
        haiku_pricing.clone(),
    );

    // Legacy model IDs (backward compatibility)
    llm_pricing.insert(
        ModelKey::new("anthropic", "claude-3-5-sonnet"),
        sonnet_pricing.clone(),
    );
    llm_pricing.insert(
        ModelKey::new("anthropic", "claude-3-5-sonnet-20241022"),
        sonnet_pricing,
    );
    llm_pricing.insert(
        ModelKey::new("anthropic", "claude-3-haiku"),
        LlmPricing {
            input_credits_per_million: 25,
            output_credits_per_million: 125,
        },
    );
    llm_pricing.insert(
        ModelKey::new("anthropic", "claude-3-opus"),
        LlmPricing {
            input_credits_per_million: 1500,
            output_credits_per_million: 7500,
        },
    );
}
