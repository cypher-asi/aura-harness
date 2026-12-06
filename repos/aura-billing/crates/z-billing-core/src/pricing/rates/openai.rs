//! The openai rate cards.

use std::collections::HashMap;

use crate::pricing::{LlmPricing, ModelKey};

/// `OpenAI` GPT models, with their `openai/` and `aura-` aliases.
#[allow(
    clippy::too_many_lines,
    reason = "a rate table: one insert per model ID"
)]
pub(super) fn insert_openai(llm_pricing: &mut HashMap<ModelKey, LlmPricing>) {
    // OpenAI models at vendor/base rates
    llm_pricing.insert(
        ModelKey::new("openai", "gpt-4o"),
        LlmPricing {
            input_credits_per_million: 250,
            output_credits_per_million: 1000,
        },
    );
    llm_pricing.insert(
        ModelKey::new("openai", "gpt-4o-mini"),
        LlmPricing {
            input_credits_per_million: 15,
            output_credits_per_million: 60,
        },
    );
    let gpt_5_4_pricing = LlmPricing {
        input_credits_per_million: 250,
        output_credits_per_million: 1500,
    };
    let gpt_5_5_pricing = LlmPricing {
        input_credits_per_million: 500,
        output_credits_per_million: 3000,
    };
    let gpt_5_6_sol_pricing = LlmPricing {
        input_credits_per_million: 400,
        output_credits_per_million: 2000,
    };
    let gpt_6_astra_pricing = LlmPricing {
        input_credits_per_million: 1000,
        output_credits_per_million: 5000,
    };
    let gpt_6_sol_pricing = LlmPricing {
        input_credits_per_million: 200,
        output_credits_per_million: 1000,
    };
    let gpt_6_luna_pricing = LlmPricing {
        input_credits_per_million: 10,
        output_credits_per_million: 50,
    };
    let gpt_5_6_terra_pricing = LlmPricing {
        input_credits_per_million: 200,
        output_credits_per_million: 1200,
    };
    let gpt_5_6_luna_pricing = LlmPricing {
        input_credits_per_million: 20,
        output_credits_per_million: 120,
    };
    let gpt_5_4_mini_pricing = LlmPricing {
        input_credits_per_million: 75,
        output_credits_per_million: 450,
    };
    let gpt_5_4_nano_pricing = LlmPricing {
        input_credits_per_million: 20,
        output_credits_per_million: 125,
    };
    for model in ["gpt-6-astra", "openai/gpt-6-astra", "aura-gpt-6-astra"] {
        llm_pricing.insert(ModelKey::new("openai", model), gpt_6_astra_pricing.clone());
    }
    for model in ["gpt-6-sol", "openai/gpt-6-sol", "aura-gpt-6-sol"] {
        llm_pricing.insert(ModelKey::new("openai", model), gpt_6_sol_pricing.clone());
    }
    for model in ["gpt-6-luna", "openai/gpt-6-luna", "aura-gpt-6-luna"] {
        llm_pricing.insert(ModelKey::new("openai", model), gpt_6_luna_pricing.clone());
    }
    for model in [
        "gpt-5.6",
        "gpt-5.6-sol",
        "openai/gpt-5.6",
        "openai/gpt-5.6-sol",
        "aura-gpt-5-6-sol",
    ] {
        llm_pricing.insert(ModelKey::new("openai", model), gpt_5_6_sol_pricing.clone());
    }
    for model in [
        "gpt-5.6-terra",
        "openai/gpt-5.6-terra",
        "aura-gpt-5-6-terra",
    ] {
        llm_pricing.insert(
            ModelKey::new("openai", model),
            gpt_5_6_terra_pricing.clone(),
        );
    }
    for model in ["gpt-5.6-luna", "openai/gpt-5.6-luna", "aura-gpt-5-6-luna"] {
        llm_pricing.insert(ModelKey::new("openai", model), gpt_5_6_luna_pricing.clone());
    }
    llm_pricing.insert(ModelKey::new("openai", "gpt-5.4"), gpt_5_4_pricing.clone());
    llm_pricing.insert(ModelKey::new("openai", "gpt-5.5"), gpt_5_5_pricing.clone());
    llm_pricing.insert(
        ModelKey::new("openai", "openai/gpt-5.4"),
        gpt_5_4_pricing.clone(),
    );
    llm_pricing.insert(
        ModelKey::new("openai", "openai/gpt-5.5"),
        gpt_5_5_pricing.clone(),
    );
    llm_pricing.insert(
        ModelKey::new("openai", "gpt-5.4-mini"),
        gpt_5_4_mini_pricing.clone(),
    );
    llm_pricing.insert(
        ModelKey::new("openai", "gpt-5.4-nano"),
        gpt_5_4_nano_pricing.clone(),
    );
    llm_pricing.insert(ModelKey::new("openai", "aura-gpt-5-4"), gpt_5_4_pricing);
    llm_pricing.insert(ModelKey::new("openai", "aura-gpt-5-5"), gpt_5_5_pricing);
    llm_pricing.insert(
        ModelKey::new("openai", "aura-gpt-5-4-mini"),
        gpt_5_4_mini_pricing,
    );
    llm_pricing.insert(
        ModelKey::new("openai", "aura-gpt-5-4-nano"),
        gpt_5_4_nano_pricing,
    );
}
