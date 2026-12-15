//! Fireworks, cross-provider and published rate-card tests.

use super::*;

#[test]
fn fireworks_kimi_discounts_cache_reads() {
    // new: (100_000 − 80_000) × 60 = 1_200_000
    // read: 80_000 × 10 = 800_000
    // output: 500 × 300 = 150_000
    // total: 2_150_000 / 1M = 2.15 × 1.20 = 2.58 → 3
    assert_eq!(
        cache_aware_cost_cents("fireworks", "aura-kimi-k2-5", 100_000, 500, 0, 80_000),
        Some(3)
    );
}

#[test]
fn fireworks_unknown_model_returns_none() {
    assert_eq!(
        cache_aware_cost_cents(
            "fireworks",
            "accounts/fireworks/models/qwen2p5-coder-7b",
            100,
            100,
            0,
            1_000,
        ),
        None
    );
}

#[test]
fn openai_cache_creation_billed_at_base_input_rate() {
    // Locks in pre-existing behavior: for OpenAI, cache_creation
    // tokens are billed at the same rate as new input (no premium).
    // new: 0 (all input was creation)
    // write: 10_000 × 500 = 5_000_000
    // output: 500 × 3000 = 1_500_000
    // total: 6_500_000 / 1M = 6.5 × 1.20 = 7.8 → 8
    assert_eq!(
        cache_aware_cost_cents("openai", "aura-gpt-5-5", 10_000, 500, 10_000, 0),
        Some(8)
    );
}

#[test]
fn deepseek_direct_and_fireworks_hosted_rates_are_distinct() {
    assert_eq!(
        cache_aware_cost_cents(
            "deepseek",
            "deepseek-v4-pro",
            1_000_000,
            500_000,
            0,
            1_000_000,
        ),
        Some(53)
    );
    assert_eq!(
        cache_aware_cost_cents(
            "fireworks",
            "aura-deepseek-v4-pro",
            1_000_000,
            500_000,
            0,
            1_000_000,
        ),
        Some(243)
    );

    // The Fireworks upstream id resolves to the same rate as the aura id.
    assert_eq!(
        cache_aware_cost_cents(
            "fireworks",
            "accounts/fireworks/models/deepseek-v4-pro-0813",
            1_000_000,
            500_000,
            0,
            1_000_000,
        ),
        cache_aware_cost_cents(
            "fireworks",
            "aura-deepseek-v4-pro",
            1_000_000,
            500_000,
            0,
            1_000_000,
        ),
    );
}

#[test]
fn fireworks_aura_aliases_resolve_to_same_rates() {
    let canonical = cache_aware_cost_cents(
        "fireworks",
        "accounts/fireworks/models/kimi-k2p5",
        100_000,
        500,
        0,
        80_000,
    );
    let alias = cache_aware_cost_cents("fireworks", "aura-kimi-k2-5", 100_000, 500, 0, 80_000);
    assert_eq!(canonical, alias);
    assert!(canonical.is_some());

    let kimi = cache_aware_cost_cents(
        "fireworks",
        "accounts/fireworks/models/kimi-k3",
        1_000_000,
        500_000,
        0,
        400_000,
    );
    assert_eq!(
        kimi,
        cache_aware_cost_cents("fireworks", "aura-kimi-k3", 1_000_000, 500_000, 0, 400_000,)
    );
    assert_eq!(kimi, Some(1130));
}

#[test]
fn new_fireworks_models_aura_aliases_resolve_to_same_rates() {
    for (alias, upstream) in [
        ("aura-minimax-m3", "accounts/fireworks/models/minimax-m3"),
        (
            "aura-minimax-m2-7",
            "accounts/fireworks/models/minimax-m2p7",
        ),
        ("aura-glm-5-1", "accounts/fireworks/models/glm-5p1"),
        ("aura-glm-5-2", "accounts/fireworks/models/glm-5p2"),
        (
            "aura-qwen3-6-plus",
            "accounts/fireworks/models/qwen3p6-plus",
        ),
        (
            "aura-qwen3-7-plus",
            "accounts/fireworks/models/qwen3p7-plus",
        ),
        (
            "aura-kimi-k2-7-code",
            "accounts/fireworks/models/kimi-k2p7-code",
        ),
    ] {
        let via_alias = cache_aware_cost_cents("fireworks", alias, 1_000_000, 500_000, 0, 200_000);
        let via_upstream =
            cache_aware_cost_cents("fireworks", upstream, 1_000_000, 500_000, 0, 200_000);
        assert_eq!(via_alias, via_upstream, "rate parity for {alias}");
        assert!(via_alias.is_some(), "rate present for {alias}");
    }
}

#[test]
fn current_rate_card_matches_provider_publications() {
    let astra = openai_rates("gpt-6-astra").unwrap();
    assert_eq!(astra.new_input_cents_per_million, 1000.0);
    assert_eq!(astra.cache_write_input_cents_per_million, 1250.0);
    assert_eq!(astra.cache_read_input_cents_per_million, 100.0);
    assert_eq!(astra.output_cents_per_million, 5000.0);

    let sol = openai_rates("gpt-6-sol").unwrap();
    assert_eq!(sol.new_input_cents_per_million, 200.0);
    assert_eq!(sol.output_cents_per_million, 1000.0);

    let luna_6 = openai_rates("gpt-6-luna").unwrap();
    assert_eq!(luna_6.new_input_cents_per_million, 10.0);
    assert_eq!(luna_6.output_cents_per_million, 50.0);

    let sol_5_6 = openai_rates("gpt-5.6-sol").unwrap();
    assert_eq!(sol_5_6.new_input_cents_per_million, 400.0);
    assert_eq!(sol_5_6.output_cents_per_million, 2000.0);

    let terra = openai_rates("gpt-5.6-terra").unwrap();
    assert_eq!(terra.new_input_cents_per_million, 200.0);
    assert_eq!(terra.cache_write_input_cents_per_million, 250.0);
    assert_eq!(terra.output_cents_per_million, 1200.0);

    let luna = openai_rates("gpt-5.6-luna").unwrap();
    assert_eq!(luna.new_input_cents_per_million, 20.0);
    assert_eq!(luna.output_cents_per_million, 120.0);

    assert_eq!(
        xai_rates("grok-4.7")
            .unwrap()
            .cache_read_input_cents_per_million,
        50.0
    );
    assert_eq!(
        xai_rates("grok-4.6")
            .unwrap()
            .cache_read_input_cents_per_million,
        50.0
    );
    assert_eq!(
        xai_rates("grok-4.5")
            .unwrap()
            .cache_read_input_cents_per_million,
        30.0
    );
    for (model, input, cache_read, output) in [
        ("accounts/fireworks/models/kimi-k3", 300.0, 30.0, 1500.0),
        (
            "accounts/fireworks/models/deepseek-v4-pro-0813",
            132.0,
            4.4,
            396.0,
        ),
        (
            "accounts/fireworks/models/deepseek-v4-flash-0731",
            22.0,
            0.7,
            66.0,
        ),
        ("accounts/fireworks/models/gpt-oss-120b", 15.0, 1.5, 60.0),
        ("accounts/fireworks/models/minimax-m3", 30.0, 6.0, 120.0),
        ("accounts/fireworks/models/glm-5p2", 140.0, 14.0, 440.0),
    ] {
        let rates = fireworks_rates(model).unwrap();
        assert_eq!(
            rates.new_input_cents_per_million, input,
            "input for {model}"
        );
        assert_eq!(
            rates.cache_read_input_cents_per_million, cache_read,
            "cache read for {model}"
        );
        assert_eq!(rates.output_cents_per_million, output, "output for {model}");
    }
}

#[test]
fn long_context_and_priority_tiers_apply_at_published_boundaries() {
    assert_eq!(
        long_context_multipliers("xai", "grok-4.6", 199_999),
        (1.0, 1.0)
    );
    assert_eq!(
        long_context_multipliers("xai", "grok-4.6", 200_000),
        (2.0, 2.0)
    );
    assert_eq!(
        long_context_multipliers("google", "gemini-2.5-pro", 200_001),
        (2.0, 1.5)
    );
    assert_eq!(
        openai_service_tier_multiplier("openai", "gpt-5.5", Some("priority")),
        2.5
    );
    assert_eq!(
        openai_service_tier_multiplier("openai", "gpt-5.6-terra", Some("fast")),
        2.0
    );
}
