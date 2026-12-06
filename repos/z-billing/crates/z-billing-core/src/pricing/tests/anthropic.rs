//! Anthropic Claude costs.

use super::*;

#[test]
fn recent_opus_versions_share_identical_pricing() {
    let config = PricingConfig::default();
    let models = [
        "claude-opus-5",
        "claude-opus-4-6",
        "claude-opus-4-7",
        "claude-opus-4-8",
        "aura-claude-opus-5",
        "aura-claude-opus-4-6",
        "aura-claude-opus-4-7",
        "aura-claude-opus-4-8",
    ];

    let baseline_cost = config.calculate_llm_cost("anthropic", "claude-opus-4-6", 10_000, 5_000);
    let baseline_reserve = config.minimum_llm_reserve_cents("anthropic", "claude-opus-4-6");

    for model in models {
        assert_eq!(
            config.calculate_llm_cost("anthropic", model, 10_000, 5_000),
            baseline_cost,
            "cost mismatch for {model}"
        );
        assert_eq!(
            config.minimum_llm_reserve_cents("anthropic", model),
            baseline_reserve,
            "reserve mismatch for {model}"
        );
    }
}

#[test]
fn calculate_llm_cost_claude_opus_5_uses_published_rates() {
    let config = PricingConfig::default();

    for model in ["claude-opus-5", "aura-claude-opus-5"] {
        assert_eq!(
            config.calculate_llm_cost("anthropic", model, 1_000_000, 1_000_000),
            3_000,
            "base cost mismatch for {model}"
        );
        assert_eq!(
            config.calculate_llm_cost_for_zero_pro_user(
                "anthropic",
                model,
                1_000_000,
                1_000_000,
                false,
            ),
            3_600,
            "marked-up cost mismatch for {model}"
        );
    }
}

#[test]
fn calculate_llm_cost_claude_opus_5_5_uses_published_rates() {
    let config = PricingConfig::default();

    for model in ["claude-opus-5-5", "aura-claude-opus-5-5"] {
        assert_eq!(
            config.calculate_llm_cost("anthropic", model, 1_000_000, 1_000_000),
            2_400,
            "base cost mismatch for {model}"
        );
        assert_eq!(
            config.calculate_llm_cost_for_zero_pro_user(
                "anthropic",
                model,
                1_000_000,
                1_000_000,
                false,
            ),
            2_880,
            "marked-up cost mismatch for {model}"
        );
    }
}

#[test]
fn calculate_llm_cost_claude_fable_5() {
    let config = PricingConfig::default();

    // Claude Fable 5: 1000 credits/1M input, 5000 credits/1M output
    // 10,000 input tokens = 10 credits
    // 5,000 output tokens = 25 credits
    let cost = config.calculate_llm_cost("anthropic", "aura-claude-fable-5", 10_000, 5_000);
    assert_eq!(cost, 35);
}

#[test]
fn calculate_llm_cost_claude_5_1_models_uses_published_base_rates() {
    let config = PricingConfig::default();

    for model in [
        "claude-fable-5-1",
        "aura-claude-fable-5-1",
        "claude-mythos-5-1",
        "aura-claude-mythos-5-1",
    ] {
        assert_eq!(
            config.calculate_llm_cost("anthropic", model, 1_000_000, 1_000_000),
            6_000,
            "base cost mismatch for {model}"
        );
        assert_eq!(
            config.calculate_llm_cost_for_zero_pro_user(
                "anthropic",
                model,
                1_000_000,
                1_000_000,
                false,
            ),
            7_200,
            "marked-up cost mismatch for {model}"
        );
    }
}

#[test]
fn calculate_llm_cost_claude_sonnet_5_uses_sonnet_rates() {
    let config = PricingConfig::default();
    let current = sonnet_5_pricing_on(chrono::Utc::now().date_naive());
    let base_cost = current.input_credits_per_million + current.output_credits_per_million;
    let marked_up_cost = (base_cost * 120 + 50) / 100;

    for model in ["claude-sonnet-5", "aura-claude-sonnet-5"] {
        assert_eq!(
            config.calculate_llm_cost("anthropic", model, 1_000_000, 1_000_000),
            base_cost,
            "base cost mismatch for {model}"
        );
        assert_eq!(
            config.calculate_llm_cost_for_zero_pro_user(
                "anthropic",
                model,
                1_000_000,
                1_000_000,
                false,
            ),
            marked_up_cost,
            "marked-up cost mismatch for {model}"
        );
    }
}

#[test]
fn sonnet_5_launch_pricing_remains_permanent() {
    let august = sonnet_5_pricing_on(chrono::NaiveDate::from_ymd_opt(2026, 8, 31).unwrap());
    let september = sonnet_5_pricing_on(chrono::NaiveDate::from_ymd_opt(2026, 9, 1).unwrap());

    assert_eq!(august.input_credits_per_million, 200);
    assert_eq!(august.output_credits_per_million, 1000);
    assert_eq!(september.input_credits_per_million, 200);
    assert_eq!(september.output_credits_per_million, 1000);
}

#[test]
fn calculate_llm_cost_claude() {
    let config = PricingConfig::default();

    // Claude Sonnet 4.6: 300 credits/1M input, 1500 credits/1M output
    // 10,000 input tokens = 3 credits
    // 5,000 output tokens = 7.5 -> 7 credits
    let cost = config.calculate_llm_cost("anthropic", "claude-sonnet-4-6", 10_000, 5_000);
    assert_eq!(cost, 10); // 3 + 7 = 10
}
