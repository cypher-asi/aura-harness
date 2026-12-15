//! Cache-aware cost tests for DeepSeek, OpenAI, xAI, Moonshot and Google.

use super::*;

#[test]
fn deepseek_cache_aware_cost_uses_cache_buckets_and_markup() {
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
            "deepseek",
            "deepseek/deepseek-v4-flash",
            1_000_000,
            500_000,
            0,
            1_000_000,
        ),
        Some(17)
    );
}

#[test]
fn deepseek_cost_override_is_absent_without_cache_buckets() {
    assert_eq!(
        cache_aware_cost_cents("deepseek", "deepseek-v4-flash", 1_000_000, 500_000, 0, 0,),
        None
    );
    // Unknown provider with cache buckets still returns None.
    assert_eq!(
        cache_aware_cost_cents("cohere", "command-r-plus", 1_000_000, 500_000, 0, 1_000_000,),
        None
    );
}

#[test]
fn openai_cache_aware_cost_discounts_cached_tokens() {
    assert_eq!(
        cache_aware_cost_cents("openai", "aura-gpt-5-5", 1_000_000, 500_000, 0, 1_000_000,),
        Some(2820)
    );
    assert_eq!(
        cache_aware_cost_cents("openai", "gpt-5.4-mini", 1_000_000, 500_000, 0, 1_000_000,),
        Some(279)
    );
}

#[test]
fn gpt_5_6_cache_writes_use_the_published_premium() {
    // Long-context Sol: 500k new @ $8/M + 200k writes @ $10/M +
    // 300k reads @ $0.80/M + 500k output @ $30/M, then 20% markup.
    assert_eq!(
        cache_aware_cost_cents(
            "openai",
            "aura-gpt-5-6-sol",
            1_000_000,
            500_000,
            200_000,
            300_000,
        ),
        Some(2549)
    );

    // Below the threshold, Luna cache writes remain 1.25x input.
    assert_eq!(
        cache_aware_cost_cents("openai", "gpt-5.6-luna", 200_000, 100_000, 100_000, 50_000,),
        Some(19)
    );
}

#[test]
fn openai_cache_cost_steps_up_only_above_the_long_context_threshold() {
    assert_eq!(
        cache_aware_cost_cents("openai", "gpt-5.5", 272_000, 100_000, 0, 272_000),
        Some(376)
    );
    assert_eq!(
        cache_aware_cost_cents("openai", "gpt-5.5", 272_001, 100_000, 0, 272_001),
        Some(573)
    );
}

#[test]
fn openai_cost_override_is_absent_without_cached_tokens_or_rates() {
    assert_eq!(
        cache_aware_cost_cents("openai", "aura-gpt-5-5", 1_000_000, 500_000, 0, 0),
        None
    );
    assert_eq!(
        cache_aware_cost_cents("openai", "gpt-4.1", 1_000_000, 500_000, 0, 1_000_000),
        None
    );
}

#[test]
fn xai_grok_cache_aware_cost_discounts_cached_tokens() {
    // Grok 4.6 stays on $0.50/M cached input and $6/M output below 200K.
    assert_eq!(
        cache_aware_cost_cents("xai", "aura-grok-4-6", 100_000, 100_000, 0, 100_000),
        Some(78)
    );
    // At exactly 200K, the whole request steps up to $1/M cached input
    // and $12/M output, then Aura applies its 20% markup.
    assert_eq!(
        cache_aware_cost_cents("xai", "aura-grok-4-6", 200_000, 100_000, 0, 200_000),
        Some(168)
    );
    // Grok 4.6 long context: 1M cached @ $1/M + 500k output @ $12/M,
    // then Aura's 20% markup.
    assert_eq!(
        cache_aware_cost_cents("xai", "aura-grok-4-6", 1_000_000, 500_000, 0, 1_000_000),
        Some(840)
    );
    // Grok's >=200K tier doubles every token rate.
    assert_eq!(
        cache_aware_cost_cents("xai", "aura-grok-4-5", 1_000_000, 500_000, 0, 1_000_000),
        Some(792)
    );
    // grok-4.3: new 0, cache_read 1M x 20, output 500k x 250.
    // (20_000_000 + 125_000_000) x 1.2 / 1M = 174
    assert_eq!(
        cache_aware_cost_cents("xai", "aura-grok-4-3", 1_000_000, 500_000, 0, 1_000_000),
        Some(348)
    );
    // grok-build-0.1: new 0, cache_read 1M x 20, output 500k x 200.
    // (20_000_000 + 100_000_000) x 1.2 / 1M = 144
    assert_eq!(
        cache_aware_cost_cents(
            "xai",
            "aura-grok-build-0-1",
            1_000_000,
            500_000,
            0,
            1_000_000
        ),
        Some(288)
    );
}

#[test]
fn moonshot_kimi_k3_cache_aware_cost_discounts_cached_tokens() {
    // 600k new × 300 + 400k cached × 30 + 500k output × 1500,
    // then Aura's 20% markup = 1,130 cents after rounding.
    assert_eq!(
        cache_aware_cost_cents("moonshot", "aura-kimi-k3", 1_000_000, 500_000, 0, 400_000,),
        Some(1130)
    );
    assert_eq!(
        cache_aware_cost_cents("moonshot", "kimi-k3", 1_000_000, 500_000, 0, 0),
        None
    );
}

#[test]
fn provider_reported_usd_ticks_convert_to_marked_up_cents() {
    assert_eq!(marked_up_cost_cents_from_usd_ticks(250_000_000), Some(3));
    assert_eq!(
        provider_cost_microusd_from_usd_ticks(250_000_000),
        Some(25_000)
    );
    assert_eq!(marked_up_cost_cents_from_usd_ticks(1), Some(1));
    assert_eq!(marked_up_cost_cents_from_usd_ticks(0), None);
}

#[test]
fn google_gemini_cache_aware_cost_discounts_cached_tokens() {
    // Gemini 2.5 Pro's >200K tier doubles input and makes output 1.5x.
    assert_eq!(
        cache_aware_cost_cents(
            "google",
            "aura-gemini-2-5-pro",
            1_000_000,
            500_000,
            0,
            1_000_000
        ),
        Some(930)
    );
    // Raw upstream name resolves to the same rate table.
    assert_eq!(
        cache_aware_cost_cents(
            "google",
            "gemini-2.5-flash",
            1_000_000,
            500_000,
            0,
            1_000_000
        ),
        cache_aware_cost_cents(
            "google",
            "aura-gemini-2-5-flash",
            1_000_000,
            500_000,
            0,
            1_000_000
        ),
    );
}

#[test]
fn google_cost_override_is_absent_without_cached_tokens() {
    assert_eq!(
        cache_aware_cost_cents("google", "aura-gemini-2-5-pro", 1_000_000, 500_000, 0, 0),
        None
    );
}
