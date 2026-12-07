//! xAI, Google, `DeepSeek`, Kimi and Fireworks costs.

use super::*;

#[test]
fn calculate_llm_cost_xai_grok_models() {
    let config = PricingConfig::default();

    // Grok 4.7 uses $2/M input and $6/M output below 200K.
    assert_eq!(
        config.calculate_llm_cost("xai", "aura-grok-4-7", 100_000, 100_000),
        80
    );
    assert_eq!(
        config.calculate_llm_cost("xai", "xai/grok-4.7", 1_000_000, 500_000),
        1_000
    );

    // Grok 4.6 retains the same rate card.
    assert_eq!(
        config.calculate_llm_cost("xai", "aura-grok-4-6", 100_000, 100_000),
        80
    );
    // At exactly 200K input, all tokens use the $4/M and $12/M rates.
    assert_eq!(
        config.calculate_llm_cost("xai", "aura-grok-4-6", 200_000, 100_000),
        200
    );

    // Grok's >=200K prompt tier doubles both input and output rates.
    let grok_4_6_cost = config.calculate_llm_cost("xai", "aura-grok-4-6", 1_000_000, 500_000);
    assert_eq!(grok_4_6_cost, 1_000);
    assert_eq!(
        config.calculate_llm_cost("xai", "grok-4.6", 1_000_000, 500_000),
        grok_4_6_cost
    );
    assert_eq!(
        config.calculate_llm_cost("xai", "xai/grok-4.6", 1_000_000, 500_000),
        grok_4_6_cost
    );

    let grok_4_5_cost = config.calculate_llm_cost("xai", "aura-grok-4-5", 1_000_000, 500_000);
    assert_eq!(grok_4_5_cost, 1_000);
    assert_eq!(
        config.calculate_llm_cost("xai", "grok-4.5", 1_000_000, 500_000),
        grok_4_5_cost
    );
    assert_eq!(
        config.calculate_llm_cost("xai", "xai/grok-4.5", 1_000_000, 500_000),
        grok_4_5_cost
    );
}

#[test]
fn calculate_llm_cost_xai_grok_4_3_and_build() {
    let config = PricingConfig::default();

    // Grok 4.3: $1.25/M input, $2.50/M output.
    let grok_4_3_cost = config.calculate_llm_cost("xai", "aura-grok-4-3", 1_000_000, 500_000);
    assert_eq!(grok_4_3_cost, 500);

    // Raw upstream and xai-prefixed forms must resolve to the same rates.
    assert_eq!(
        config.calculate_llm_cost("xai", "grok-4.3", 1_000_000, 500_000),
        grok_4_3_cost
    );
    assert_eq!(
        config.calculate_llm_cost("xai", "xai/grok-4.3", 1_000_000, 500_000),
        grok_4_3_cost
    );

    // Grok Build 0.1: $1/M input, $2/M output.
    let grok_build_cost =
        config.calculate_llm_cost("xai", "aura-grok-build-0-1", 1_000_000, 500_000);
    assert_eq!(grok_build_cost, 400);
    assert_eq!(
        config.calculate_llm_cost("xai", "grok-build-0.1", 1_000_000, 500_000),
        grok_build_cost
    );
    assert_eq!(
        config.calculate_llm_cost("xai", "xai/grok-code-fast-1", 1_000_000, 500_000),
        grok_build_cost
    );
}

#[test]
fn calculate_llm_cost_gemini_models() {
    let config = PricingConfig::default();

    // Pro models step up above a 200K-token prompt.
    let pro_cost = config.calculate_llm_cost("google", "aura-gemini-2-5-pro", 1_000_000, 500_000);
    assert_eq!(pro_cost, 1_000);

    // The branded alias and the raw upstream name resolve to the same rate.
    let pro_cost_raw = config.calculate_llm_cost("google", "gemini-2.5-pro", 1_000_000, 500_000);
    assert_eq!(pro_cost_raw, pro_cost);

    // gemini-3.1-pro (newest, most expensive tier): 200 in / 1200 out.
    let gemini_3_pro_cost =
        config.calculate_llm_cost("google", "aura-gemini-3-1-pro", 1_000_000, 500_000);
    assert_eq!(gemini_3_pro_cost, 1_300);

    // Flash-Lite 2.5 (cheapest tier): 10 in / 40 out.
    let flash_lite_cost =
        config.calculate_llm_cost("google", "gemini-2.5-flash-lite", 1_000_000, 500_000);
    assert_eq!(flash_lite_cost, 30);
}

#[test]
fn calculate_llm_cost_deepseek_v4() {
    let config = PricingConfig::default();

    let pro_cost = config.calculate_llm_cost("deepseek", "deepseek-v4-pro", 1_000_000, 500_000);
    let flash_cost =
        config.calculate_llm_cost("deepseek", "deepseek/deepseek-v4-flash", 1_000_000, 500_000);
    let legacy_chat_cost =
        config.calculate_llm_cost("deepseek", "deepseek-chat", 1_000_000, 500_000);

    assert_eq!(pro_cost, 87);
    assert_eq!(flash_cost, 28);
    assert_eq!(legacy_chat_cost, flash_cost);
}

#[test]
fn calculate_llm_cost_kimi_models() {
    let config = PricingConfig::default();

    let k3_cost = config.calculate_llm_cost("moonshot", "aura-kimi-k3", 1_000_000, 500_000);
    let k2_7_cost =
        config.calculate_llm_cost("fireworks", "aura-kimi-k2-7-code", 1_000_000, 500_000);
    let k2_6_cost = config.calculate_llm_cost("fireworks", "aura-kimi-k2-6", 1_000_000, 500_000);
    let k2_5_cost = config.calculate_llm_cost(
        "fireworks",
        "accounts/fireworks/models/kimi-k2p5",
        1_000_000,
        500_000,
    );
    let k2_5_turbo_cost = config.calculate_llm_cost(
        "fireworks",
        "accounts/fireworks/routers/kimi-k2p5-turbo",
        1_000_000,
        500_000,
    );
    let k2_6_turbo_cost = config.calculate_llm_cost(
        "fireworks",
        "accounts/fireworks/routers/kimi-k2p6-turbo",
        1_000_000,
        500_000,
    );
    let k2_thinking_cost = config.calculate_llm_cost(
        "fireworks",
        "accounts/fireworks/models/kimi-k2-thinking",
        1_000_000,
        500_000,
    );

    assert_eq!(k3_cost, 1050);
    assert_eq!(k2_7_cost, 295);
    assert_eq!(k2_6_cost, 295);
    assert_eq!(k2_5_cost, 210);
    assert_eq!(k2_5_turbo_cost, 346);
    assert_eq!(k2_6_turbo_cost, 600);
    assert_eq!(k2_thinking_cost, 185);
}

#[test]
fn calculate_llm_cost_visible_fireworks_models() {
    let config = PricingConfig::default();

    for (aura_model, fireworks_model, expected_cost) in [
        ("aura-kimi-k2-5", "accounts/fireworks/models/kimi-k2p5", 210),
        ("aura-kimi-k2-6", "accounts/fireworks/models/kimi-k2p6", 295),
        (
            "aura-kimi-k2-7-code",
            "accounts/fireworks/models/kimi-k2p7-code",
            295,
        ),
        (
            "aura-oss-120b",
            "accounts/fireworks/models/gpt-oss-120b",
            45,
        ),
    ] {
        let aura_cost = config.calculate_llm_cost("fireworks", aura_model, 1_000_000, 500_000);
        let fireworks_cost =
            config.calculate_llm_cost("fireworks", fireworks_model, 1_000_000, 500_000);

        assert_eq!(aura_cost, fireworks_cost);
        assert_eq!(aura_cost, expected_cost);
    }
}

#[test]
fn calculate_llm_cost_new_fireworks_models() {
    let config = PricingConfig::default();

    for (aura_model, fireworks_model, expected_cost) in [
        (
            "aura-minimax-m3",
            "accounts/fireworks/models/minimax-m3",
            90,
        ),
        (
            "aura-minimax-m2-7",
            "accounts/fireworks/models/minimax-m2p7",
            90,
        ),
        ("aura-glm-5-1", "accounts/fireworks/models/glm-5p1", 360),
        ("aura-glm-5-2", "accounts/fireworks/models/glm-5p2", 360),
        (
            "aura-qwen3-6-plus",
            "accounts/fireworks/models/qwen3p6-plus",
            200,
        ),
        (
            "aura-qwen3-7-plus",
            "accounts/fireworks/models/qwen3p7-plus",
            120,
        ),
        (
            "aura-kimi-k2-7-code",
            "accounts/fireworks/models/kimi-k2p7-code",
            295,
        ),
        (
            "aura-gemma-4-31b",
            "accounts/fireworks/models/gemma-4-31b-it",
            135,
        ),
        (
            "aura-gemma-4-26b-a4b",
            "accounts/fireworks/models/gemma-4-26b-a4b-it",
            75,
        ),
    ] {
        let aura_cost = config.calculate_llm_cost("fireworks", aura_model, 1_000_000, 500_000);
        let fireworks_cost =
            config.calculate_llm_cost("fireworks", fireworks_model, 1_000_000, 500_000);

        assert_eq!(aura_cost, fireworks_cost, "parity for {aura_model}");
        assert_eq!(aura_cost, expected_cost, "cost for {aura_model}");
    }
}
