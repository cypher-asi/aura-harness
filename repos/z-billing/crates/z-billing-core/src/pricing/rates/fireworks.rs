//! The fireworks rate cards.

use std::collections::HashMap;

use crate::pricing::{LlmPricing, ModelKey};

/// Fireworks-hosted open-weight models.
pub(super) fn insert_fireworks(llm_pricing: &mut HashMap<ModelKey, LlmPricing>) {
    // Fireworks-hosted open-weight models at vendor/base rates.
    let kimi_k2_5_pricing = LlmPricing {
        input_credits_per_million: 60,
        output_credits_per_million: 300,
    };
    let kimi_k2_5_turbo_pricing = LlmPricing {
        input_credits_per_million: 99,
        output_credits_per_million: 494,
    };
    let kimi_k2_6_pricing = LlmPricing {
        input_credits_per_million: 95,
        output_credits_per_million: 400,
    };
    let kimi_k2_7_code_pricing = LlmPricing {
        input_credits_per_million: 95,
        output_credits_per_million: 400,
    };
    let kimi_k2_6_turbo_pricing = LlmPricing {
        input_credits_per_million: 200,
        output_credits_per_million: 800,
    };
    let kimi_k2_base_pricing = LlmPricing {
        input_credits_per_million: 60,
        output_credits_per_million: 250,
    };
    let gpt_oss_120b_pricing = LlmPricing {
        input_credits_per_million: 15,
        output_credits_per_million: 60,
    };
    llm_pricing.insert(
        ModelKey::new("fireworks", "aura-kimi-k2-5"),
        kimi_k2_5_pricing.clone(),
    );
    llm_pricing.insert(
        ModelKey::new("fireworks", "accounts/fireworks/models/kimi-k2p5"),
        kimi_k2_5_pricing,
    );
    llm_pricing.insert(
        ModelKey::new("fireworks", "accounts/fireworks/models/kimi-k2p5-turbo"),
        kimi_k2_5_turbo_pricing.clone(),
    );
    llm_pricing.insert(
        ModelKey::new("fireworks", "accounts/fireworks/routers/kimi-k2p5-turbo"),
        kimi_k2_5_turbo_pricing,
    );
    llm_pricing.insert(
        ModelKey::new("fireworks", "aura-kimi-k2-6"),
        kimi_k2_6_pricing.clone(),
    );
    llm_pricing.insert(
        ModelKey::new("fireworks", "accounts/fireworks/models/kimi-k2p6"),
        kimi_k2_6_pricing,
    );
    llm_pricing.insert(
        ModelKey::new("fireworks", "aura-kimi-k2-7-code"),
        kimi_k2_7_code_pricing.clone(),
    );
    llm_pricing.insert(
        ModelKey::new("fireworks", "accounts/fireworks/models/kimi-k2p7-code"),
        kimi_k2_7_code_pricing,
    );
    llm_pricing.insert(
        ModelKey::new("fireworks", "accounts/fireworks/models/kimi-k2p6-turbo"),
        kimi_k2_6_turbo_pricing.clone(),
    );
    llm_pricing.insert(
        ModelKey::new("fireworks", "accounts/fireworks/routers/kimi-k2p6-turbo"),
        kimi_k2_6_turbo_pricing,
    );
    llm_pricing.insert(
        ModelKey::new("fireworks", "accounts/fireworks/models/kimi-k2-thinking"),
        kimi_k2_base_pricing.clone(),
    );
    llm_pricing.insert(
        ModelKey::new(
            "fireworks",
            "accounts/fireworks/models/kimi-k2-instruct-0905",
        ),
        kimi_k2_base_pricing,
    );
    llm_pricing.insert(
        ModelKey::new("fireworks", "aura-oss-120b"),
        gpt_oss_120b_pricing.clone(),
    );
    llm_pricing.insert(
        ModelKey::new("fireworks", "accounts/fireworks/models/gpt-oss-120b"),
        gpt_oss_120b_pricing,
    );
}

/// More Fireworks-hosted open-weight models.
pub(super) fn insert_fireworks_more(llm_pricing: &mut HashMap<ModelKey, LlmPricing>) {
    // Additional Fireworks-hosted open-weight models. Gemma variants are
    // tier-priced by Fireworks (uniform input/output, no cached-input
    // discount), so input and output rates match.
    let minimax_m3_pricing = LlmPricing {
        input_credits_per_million: 30,
        output_credits_per_million: 120,
    };
    let minimax_m2_7_pricing = LlmPricing {
        input_credits_per_million: 30,
        output_credits_per_million: 120,
    };
    let glm_5_1_pricing = LlmPricing {
        input_credits_per_million: 140,
        output_credits_per_million: 440,
    };
    let glm_5_2_pricing = LlmPricing {
        input_credits_per_million: 140,
        output_credits_per_million: 440,
    };
    let qwen3_6_plus_pricing = LlmPricing {
        input_credits_per_million: 50,
        output_credits_per_million: 300,
    };
    let qwen3_7_plus_pricing = LlmPricing {
        input_credits_per_million: 40,
        output_credits_per_million: 160,
    };
    let gemma_4_31b_pricing = LlmPricing {
        input_credits_per_million: 90,
        output_credits_per_million: 90,
    };
    let gemma_4_26b_a4b_pricing = LlmPricing {
        input_credits_per_million: 50,
        output_credits_per_million: 50,
    };
    llm_pricing.insert(
        ModelKey::new("fireworks", "aura-minimax-m3"),
        minimax_m3_pricing.clone(),
    );
    llm_pricing.insert(
        ModelKey::new("fireworks", "accounts/fireworks/models/minimax-m3"),
        minimax_m3_pricing,
    );
    llm_pricing.insert(
        ModelKey::new("fireworks", "aura-minimax-m2-7"),
        minimax_m2_7_pricing.clone(),
    );
    llm_pricing.insert(
        ModelKey::new("fireworks", "accounts/fireworks/models/minimax-m2p7"),
        minimax_m2_7_pricing,
    );
    llm_pricing.insert(
        ModelKey::new("fireworks", "aura-glm-5-1"),
        glm_5_1_pricing.clone(),
    );
    llm_pricing.insert(
        ModelKey::new("fireworks", "accounts/fireworks/models/glm-5p1"),
        glm_5_1_pricing,
    );
    llm_pricing.insert(
        ModelKey::new("fireworks", "aura-glm-5-2"),
        glm_5_2_pricing.clone(),
    );
    llm_pricing.insert(
        ModelKey::new("fireworks", "accounts/fireworks/models/glm-5p2"),
        glm_5_2_pricing,
    );
    llm_pricing.insert(
        ModelKey::new("fireworks", "aura-qwen3-6-plus"),
        qwen3_6_plus_pricing.clone(),
    );
    llm_pricing.insert(
        ModelKey::new("fireworks", "accounts/fireworks/models/qwen3p6-plus"),
        qwen3_6_plus_pricing,
    );
    llm_pricing.insert(
        ModelKey::new("fireworks", "aura-qwen3-7-plus"),
        qwen3_7_plus_pricing.clone(),
    );
    llm_pricing.insert(
        ModelKey::new("fireworks", "accounts/fireworks/models/qwen3p7-plus"),
        qwen3_7_plus_pricing,
    );
    llm_pricing.insert(
        ModelKey::new("fireworks", "aura-gemma-4-31b"),
        gemma_4_31b_pricing.clone(),
    );
    llm_pricing.insert(
        ModelKey::new("fireworks", "accounts/fireworks/models/gemma-4-31b-it"),
        gemma_4_31b_pricing,
    );
    llm_pricing.insert(
        ModelKey::new("fireworks", "aura-gemma-4-26b-a4b"),
        gemma_4_26b_a4b_pricing.clone(),
    );
    llm_pricing.insert(
        ModelKey::new("fireworks", "accounts/fireworks/models/gemma-4-26b-a4b-it"),
        gemma_4_26b_a4b_pricing,
    );
}
