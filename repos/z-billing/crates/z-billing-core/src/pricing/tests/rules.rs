//! Markup, minimums, reserves, compute and conversions.

use super::*;

#[test]
fn calculate_llm_cost_applies_zero_pro_markup() {
    let config = PricingConfig::default();

    let non_zero_pro_cost = config.calculate_llm_cost_for_zero_pro_user(
        "anthropic",
        "claude-sonnet-4-6",
        10_000,
        5_000,
        false,
    );
    let zero_pro_cost = config.calculate_llm_cost_for_zero_pro_user(
        "anthropic",
        "claude-sonnet-4-6",
        10_000,
        5_000,
        true,
    );

    // 20% markup for everyone — Zero Pro gets same rate
    assert_eq!(non_zero_pro_cost, 12);
    assert_eq!(zero_pro_cost, 12);

    let kimi_k3_cost = config.calculate_llm_cost_for_zero_pro_user(
        "moonshot",
        "aura-kimi-k3",
        1_000_000,
        500_000,
        false,
    );
    assert_eq!(kimi_k3_cost, 1260);
}

#[test]
fn calculate_llm_cost_for_zero_pro_matches_small_usage_rounding_behavior() {
    let config = PricingConfig::default();

    let non_zero_pro_cost = config.calculate_llm_cost_for_zero_pro_user(
        "anthropic",
        "claude-sonnet-4-6",
        2_000,
        2_000,
        false,
    );

    assert_eq!(non_zero_pro_cost, 3);
}

#[test]
fn calculate_llm_cost_for_plan_ignores_billing_plan() {
    let config = PricingConfig::default();

    let free_cost = config.calculate_llm_cost_for_plan(
        "anthropic",
        "claude-sonnet-4-6",
        10_000,
        5_000,
        &Plan::Mortal,
    );
    let pro_plan_cost = config.calculate_llm_cost_for_plan(
        "anthropic",
        "claude-sonnet-4-6",
        10_000,
        5_000,
        &Plan::Pro,
    );

    // 20% markup across the board — all plans pay the same rate
    assert_eq!(free_cost, 12);
    assert_eq!(pro_plan_cost, 12);
}

#[test]
fn calculate_llm_cost_small_usage_minimum() {
    let config = PricingConfig::default();

    // Very small usage should still cost at least 1 credit
    let cost = config.calculate_llm_cost("anthropic", "claude-sonnet-4-6", 100, 50);
    assert_eq!(cost, 1);
}

#[test]
fn calculate_llm_cost_unknown_model() {
    let config = PricingConfig::default();

    // Unknown model uses default pricing
    let cost = config.calculate_llm_cost("unknown", "mystery-model", 1_000_000, 0);
    assert_eq!(cost, 100); // Default input: 100 credits/1M
}

#[test]
fn deepseek_via_fireworks_uses_the_hosted_rate_card() {
    let config = PricingConfig::default();

    let via_fireworks = config.calculate_llm_cost_for_zero_pro_user(
        "fireworks",
        "aura-deepseek-v4-pro",
        1_000_000,
        1_000_000,
        false,
    );
    let via_deepseek = config.calculate_llm_cost_for_zero_pro_user(
        "deepseek",
        "deepseek-v4-pro",
        1_000_000,
        1_000_000,
        false,
    );
    assert_eq!(via_fireworks, 627);
    assert_eq!(via_deepseek, 157);
}

#[test]
fn minimum_llm_reserve_uses_same_pricing_table() {
    let config = PricingConfig::default();

    // Reserve amounts with 20% markup across the board
    assert_eq!(
        config.minimum_llm_reserve_cents("anthropic", "aura-claude-opus-4-7"),
        5
    );
    assert_eq!(
        config.minimum_llm_reserve_cents("openai", "aura-gpt-5-4"),
        3
    );
    assert_eq!(
        config.minimum_llm_reserve_cents("fireworks", "aura-oss-120b"),
        1
    );
}

#[test]
fn minimum_llm_reserve_cents_for_zero_pro_same_as_non_pro() {
    let config = PricingConfig::default();

    // 20% markup for everyone — Zero Pro doesn't get lower reserve
    assert_eq!(
        config.minimum_llm_reserve_cents_for_zero_pro_user(
            "anthropic",
            "aura-claude-opus-4-7",
            false,
        ),
        5
    );
    assert_eq!(
        config.minimum_llm_reserve_cents_for_zero_pro_user(
            "anthropic",
            "aura-claude-opus-4-7",
            true,
        ),
        5
    );
}

#[test]
fn minimum_llm_reserve_cents_for_plan_ignores_billing_plan() {
    let config = PricingConfig::default();

    assert_eq!(
        config
            .minimum_llm_reserve_cents_for_plan("anthropic", "aura-claude-opus-4-7", &Plan::Free,),
        5
    );
    assert_eq!(
        config.minimum_llm_reserve_cents_for_plan("anthropic", "aura-claude-opus-4-7", &Plan::Pro,),
        5
    );
}

#[test]
fn calculate_compute_cost() {
    let config = PricingConfig::default();

    // 2 CPU hours at 6 credits/hour = 12 credits
    // 4 GB-hours at 2 credits/GB-hour = 8 credits
    let cost = config.calculate_compute_cost(2.0, 4.0);
    assert_eq!(cost, 20);
}

#[test]
fn usd_to_credits_conversion() {
    let config = PricingConfig::default();

    // $50 = 5000 credits at 0.01 rate
    assert_eq!(config.usd_to_credits(50.0), 5000);
    assert_eq!(config.usd_to_credits(1.0), 100);
}

#[test]
fn credits_to_usd_conversion() {
    let config = PricingConfig::default();

    // 5000 credits = $50 at 0.01 rate
    assert!((config.credits_to_usd(5000) - 50.0).abs() < 0.001);
}
