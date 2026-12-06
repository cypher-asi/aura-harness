//! `OpenAI` GPT costs, long context included.

use super::*;

#[test]
fn calculate_llm_cost_gpt_5_5() {
    let config = PricingConfig::default();

    // GPT-5.5: 500 credits/1M input, 3000 credits/1M output
    // 10,000 input tokens = 5 credits
    // 5,000 output tokens = 15 credits
    let cost = config.calculate_llm_cost("openai", "aura-gpt-5-5", 10_000, 5_000);
    assert_eq!(cost, 20);
}

#[test]
fn calculate_llm_cost_gpt_5_6_family() {
    let config = PricingConfig::default();

    assert_eq!(
        config.calculate_llm_cost("openai", "aura-gpt-5-6-sol", 100_000, 100_000),
        240
    );
    assert_eq!(
        config.calculate_llm_cost("openai", "gpt-5.6-terra", 100_000, 100_000),
        140
    );
    assert_eq!(
        config.calculate_llm_cost("openai", "openai/gpt-5.6-luna", 100_000, 100_000),
        14
    );

    // Sol long context: 1M input @ $8/M + 500k output @ $30/M.
    assert_eq!(
        config.calculate_llm_cost("openai", "gpt-5.6", 1_000_000, 500_000),
        2_300
    );
}

#[test]
fn calculate_llm_cost_gpt_6_family() {
    let config = PricingConfig::default();

    assert_eq!(
        config.calculate_llm_cost("openai", "aura-gpt-6-astra", 100_000, 100_000),
        600
    );
    assert_eq!(
        config.calculate_llm_cost("openai", "openai/gpt-6-sol", 100_000, 100_000),
        120
    );
    assert_eq!(
        config.calculate_llm_cost("openai", "gpt-6-luna", 100_000, 100_000),
        6
    );

    // GPT-6 uses the same published >272K 2x input / 1.5x output step.
    assert_eq!(
        config.calculate_llm_cost("openai", "gpt-6-sol", 1_000_000, 500_000),
        1_150
    );
}

#[test]
fn calculate_llm_cost_applies_openai_long_context_rates_above_272k() {
    let config = PricingConfig::default();

    let at_threshold = config.calculate_llm_cost("openai", "aura-gpt-5-5", 272_000, 100_000);
    assert_eq!(at_threshold, 436);

    // GPT-5.5 long context: $10/M input and $45/M output.
    let over_threshold = config.calculate_llm_cost("openai", "aura-gpt-5-5", 272_001, 100_000);
    assert_eq!(over_threshold, 722);

    // The raw OpenAI-prefixed alias uses the same step-up.
    assert_eq!(
        config.calculate_llm_cost("openai", "openai/gpt-5.5", 272_001, 100_000),
        over_threshold
    );

    // GPT-5.4 follows the same published long-context rule.
    assert_eq!(
        config.calculate_llm_cost("openai", "aura-gpt-5-4", 1_000_000, 500_000),
        1_625
    );
}

#[test]
fn marked_up_openai_long_context_cost_uses_the_same_rate_step() {
    let config = PricingConfig::default();
    let cost = config.calculate_llm_cost_for_zero_pro_user(
        "openai",
        "aura-gpt-5-5",
        272_001,
        100_000,
        false,
    );
    assert_eq!(cost, 866);
}
