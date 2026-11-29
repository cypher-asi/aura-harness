//! Anthropic cache, TTL, fast-mode and geography pricing tests.

use super::*;

#[test]
fn anthropic_opus_charges_cache_read_tokens() {
    // Mirrors a realistic Claude Code follow-up turn: tiny new input,
    // most of the prompt served from cache, modest output.
    // new: 1 × 500 = 500
    // read: 50_000 × 50 = 2_500_000
    // output: 595 × 2500 = 1_487_500
    // total: 3_988_000 / 1M = 3.988 × 1.20 = 4.7856 → 5
    assert_eq!(
        cache_aware_cost_cents("anthropic", "claude-opus-4-7", 1, 595, 0, 50_000),
        Some(5)
    );
}

#[test]
fn anthropic_opus_5_uses_ttl_specific_cache_rates() {
    let usage = UsageCostInput {
        input_tokens: 1_000_000,
        output_tokens: 1_000_000,
        cache_creation_input_tokens: 2_000_000,
        cache_creation_5m_input_tokens: 1_000_000,
        cache_creation_1h_input_tokens: 1_000_000,
        cache_read_input_tokens: 1_000_000,
        ..UsageCostInput::default()
    };
    let date = chrono::NaiveDate::from_ymd_opt(2026, 7, 25).unwrap();

    for model in ["claude-opus-5", "aura-claude-opus-5"] {
        let estimate =
            estimate_usage_cost_on("anthropic", model, &usage, date).expect("Opus 5 pricing");
        assert_eq!(
            estimate.provider_cost_microusd, 46_750_000,
            "provider cost mismatch for {model}"
        );
        assert_eq!(
            estimate.billed_cost_cents, 5_610,
            "marked-up cost mismatch for {model}"
        );
    }
}

#[test]
fn anthropic_opus_5_5_uses_published_cache_rates() {
    let usage = UsageCostInput {
        input_tokens: 1_000_000,
        output_tokens: 1_000_000,
        cache_creation_input_tokens: 1_000_000,
        cache_creation_5m_input_tokens: 1_000_000,
        cache_read_input_tokens: 1_000_000,
        ..UsageCostInput::default()
    };
    let date = chrono::NaiveDate::from_ymd_opt(2026, 9, 26).unwrap();

    for model in ["claude-opus-5-5", "aura-claude-opus-5-5"] {
        let estimate =
            estimate_usage_cost_on("anthropic", model, &usage, date).expect("Opus 5.5 pricing");
        assert_eq!(estimate.provider_cost_microusd, 29_200_000);
        assert_eq!(estimate.billed_cost_cents, 3504);
    }
}

#[test]
fn anthropic_opus_5_fast_mode_doubles_all_token_rates() {
    let usage = UsageCostInput {
        input_tokens: 1_000_000,
        output_tokens: 1_000_000,
        cache_creation_input_tokens: 2_000_000,
        cache_creation_5m_input_tokens: 1_000_000,
        cache_creation_1h_input_tokens: 1_000_000,
        cache_read_input_tokens: 1_000_000,
        speed: Some("fast".to_string()),
        ..UsageCostInput::default()
    };
    let estimate = estimate_usage_cost_on(
        "anthropic",
        "aura-claude-opus-5",
        &usage,
        chrono::NaiveDate::from_ymd_opt(2026, 7, 25).unwrap(),
    )
    .expect("Opus 5 fast-mode pricing");

    assert_eq!(estimate.provider_cost_microusd, 93_500_000);
    assert_eq!(estimate.billed_cost_cents, 11_220);
}

#[test]
fn anthropic_sonnet_charges_cache_creation_at_premium() {
    // Cache-write turn with no new input outside the cache block.
    // write: 50_000 × 375 = 18_750_000
    // output: 600 × 1500 = 900_000
    // total: 19_650_000 / 1M = 19.65 × 1.20 = 23.58 → 24
    assert_eq!(
        cache_aware_cost_cents("anthropic", "claude-sonnet-4-6", 0, 600, 50_000, 0),
        Some(24)
    );
}

#[test]
fn anthropic_estimate_includes_cache_ttl_tools_and_geography() {
    let estimate = estimate_usage_cost_on(
        "anthropic",
        "claude-sonnet-5",
        &UsageCostInput {
            input_tokens: 100_000,
            output_tokens: 10_000,
            cache_creation_input_tokens: 300_000,
            cache_creation_5m_input_tokens: 200_000,
            cache_creation_1h_input_tokens: 100_000,
            cache_read_input_tokens: 500_000,
            web_search_requests: 2,
            web_fetch_requests: 3,
            service_tier: Some("standard".to_string()),
            inference_geo: Some("us".to_string()),
            ..UsageCostInput::default()
        },
        chrono::NaiveDate::from_ymd_opt(2026, 7, 22).unwrap(),
    )
    .expect("Sonnet 5 pricing");

    // Promotional token cost is 130 cents, US-only inference adds 10%, and two web
    // searches add 2 cents. Web fetch has no separate request charge.
    assert_eq!(estimate.provider_cost_microusd, 1_450_000);
    assert_eq!(estimate.billed_cost_cents, 174);
    assert_eq!(estimate.markup_bps, 2_000);
}

#[test]
fn sonnet_5_launch_pricing_remains_permanent() {
    let usage = UsageCostInput {
        input_tokens: 1_000_000,
        output_tokens: 1_000_000,
        ..UsageCostInput::default()
    };
    let promotional = estimate_usage_cost_on(
        "anthropic",
        "claude-sonnet-5",
        &usage,
        chrono::NaiveDate::from_ymd_opt(2026, 8, 31).unwrap(),
    )
    .unwrap();
    let standard = estimate_usage_cost_on(
        "anthropic",
        "claude-sonnet-5",
        &usage,
        chrono::NaiveDate::from_ymd_opt(2026, 9, 1).unwrap(),
    )
    .unwrap();

    assert_eq!(promotional.provider_cost_microusd, 12_000_000);
    assert_eq!(standard.provider_cost_microusd, 12_000_000);
}

#[test]
fn anthropic_fast_mode_uses_premium_opus_rates() {
    let usage = UsageCostInput {
        input_tokens: 1_000_000,
        output_tokens: 1_000_000,
        speed: Some("fast".to_string()),
        ..UsageCostInput::default()
    };
    let date = chrono::NaiveDate::from_ymd_opt(2026, 7, 22).unwrap();
    let opus_48 = estimate_usage_cost_on("anthropic", "claude-opus-4-8", &usage, date).unwrap();
    let opus_47 = estimate_usage_cost_on("anthropic", "claude-opus-4-7", &usage, date).unwrap();

    assert_eq!(opus_48.provider_cost_microusd, 60_000_000);
    assert_eq!(opus_47.provider_cost_microusd, 30_000_000);
}

#[test]
fn anthropic_fable_charges_all_cache_buckets() {
    for model in ["claude-fable-5", "aura-claude-fable-5"] {
        assert_eq!(
            cache_aware_cost_cents(
                "anthropic",
                model,
                1_000_000,
                1_000_000,
                1_000_000,
                1_000_000,
            ),
            Some(8_820),
            "cache-aware cost mismatch for {model}"
        );
    }
}

#[test]
fn anthropic_5_1_models_use_discounted_cache_reads_and_ttl_writes() {
    let usage = UsageCostInput {
        input_tokens: 1_000_000,
        output_tokens: 1_000_000,
        cache_creation_input_tokens: 2_000_000,
        cache_creation_5m_input_tokens: 1_000_000,
        cache_creation_1h_input_tokens: 1_000_000,
        cache_read_input_tokens: 1_000_000,
        ..UsageCostInput::default()
    };
    let date = chrono::NaiveDate::from_ymd_opt(2026, 9, 2).unwrap();

    for model in [
        "claude-fable-5-1",
        "aura-claude-fable-5-1",
        "claude-mythos-5-1",
        "aura-claude-mythos-5-1",
    ] {
        let estimate =
            estimate_usage_cost_on("anthropic", model, &usage, date).expect("Claude 5.1 pricing");
        assert_eq!(estimate.provider_cost_microusd, 92_750_000, "{model}");
        assert_eq!(estimate.billed_cost_cents, 11_130, "{model}");
    }
}

#[test]
fn anthropic_haiku_applies_minimum_credit_floor() {
    // Tiny call: rounded cost is < 1 cent but cache tokens are present,
    // so the 1-credit floor applies.
    assert_eq!(
        cache_aware_cost_cents("anthropic", "claude-haiku-4-5-20251001", 10, 100, 0, 1_000),
        Some(1)
    );
}

#[test]
fn anthropic_treats_input_tokens_as_new_only() {
    // For Anthropic, `input_tokens` already excludes cache_read tokens.
    // The function must NOT subtract cache_read from input_tokens.
    // new: 10 × 500 = 5_000
    // read: 100_000 × 50 = 5_000_000
    // total: 5_005_000 / 1M = 5.005 × 1.20 = 6.006 → 6
    assert_eq!(
        cache_aware_cost_cents("anthropic", "claude-opus-4-7", 10, 0, 0, 100_000),
        Some(6)
    );
}

#[test]
fn anthropic_cost_override_is_absent_without_cache_tokens() {
    // No cache fields → fall back to z-billing's token-only math.
    assert_eq!(
        cache_aware_cost_cents("anthropic", "claude-opus-4-7", 100, 100, 0, 0),
        None
    );
}

#[test]
fn anthropic_aura_aliases_resolve_to_same_rates() {
    // aura-* aliases must produce identical costs to canonical model names.
    let canonical = cache_aware_cost_cents("anthropic", "claude-opus-4-7", 1, 595, 0, 50_000);
    let alias = cache_aware_cost_cents("anthropic", "aura-claude-opus-4-7", 1, 595, 0, 50_000);
    assert_eq!(canonical, alias);
    assert!(canonical.is_some());
}

#[test]
fn anthropic_mixed_cache_creation_and_read() {
    // Realistic: an agentic turn that both writes new content to cache
    // and reads existing cached content.
    // new: 5 × 500 = 2_500
    // write: 20_000 × 625 = 12_500_000
    // read: 80_000 × 50 = 4_000_000
    // output: 400 × 2500 = 1_000_000
    // total: 17_502_500 / 1M = 17.5025 × 1.20 = 21.003 → 21
    assert_eq!(
        cache_aware_cost_cents("anthropic", "claude-opus-4-7", 5, 400, 20_000, 80_000),
        Some(21)
    );
}

#[test]
fn anthropic_unknown_model_returns_none() {
    // Models not in the rates table fall through so z-billing's
    // per-model pricing applies (or default fallback).
    assert_eq!(
        cache_aware_cost_cents("anthropic", "claude-3-5-sonnet", 100, 100, 0, 1_000),
        None
    );
}
