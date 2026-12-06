//! The google rate cards.

use std::collections::HashMap;

use crate::pricing::{LlmPricing, ModelKey};

/// Google Gemini models.
pub(super) fn insert_google(llm_pricing: &mut HashMap<ModelKey, LlmPricing>) {
    // Google Gemini chat models at vendor/base rates (credits = USD/1M
    // tokens x 100; 1 Z = $0.01). Pro tiers use the flat (<=200k prompt)
    // rate. Each model is registered under both its branded `aura-gemini-*`
    // alias (what aura-router sends) and the raw upstream model name (what
    // the streaming path may report).
    let gemini_pricing: [(&str, &str, LlmPricing); 7] = [
        (
            "aura-gemini-3-1-pro",
            "gemini-3.1-pro-preview",
            LlmPricing {
                input_credits_per_million: 200,
                output_credits_per_million: 1200,
            },
        ),
        (
            "aura-gemini-3-5-flash",
            "gemini-3.5-flash",
            LlmPricing {
                input_credits_per_million: 150,
                output_credits_per_million: 900,
            },
        ),
        (
            "aura-gemini-3-flash",
            "gemini-3-flash-preview",
            LlmPricing {
                input_credits_per_million: 50,
                output_credits_per_million: 300,
            },
        ),
        (
            "aura-gemini-3-1-flash-lite",
            "gemini-3.1-flash-lite",
            LlmPricing {
                input_credits_per_million: 25,
                output_credits_per_million: 150,
            },
        ),
        (
            "aura-gemini-2-5-pro",
            "gemini-2.5-pro",
            LlmPricing {
                input_credits_per_million: 125,
                output_credits_per_million: 1000,
            },
        ),
        (
            "aura-gemini-2-5-flash",
            "gemini-2.5-flash",
            LlmPricing {
                input_credits_per_million: 30,
                output_credits_per_million: 250,
            },
        ),
        (
            "aura-gemini-2-5-flash-lite",
            "gemini-2.5-flash-lite",
            LlmPricing {
                input_credits_per_million: 10,
                output_credits_per_million: 40,
            },
        ),
    ];
    for (alias, upstream, pricing) in gemini_pricing {
        llm_pricing.insert(ModelKey::new("google", alias), pricing.clone());
        llm_pricing.insert(ModelKey::new("google", upstream), pricing);
    }
}
