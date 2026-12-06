//! Model makers and the default rate table.

use super::*;

#[test]
fn maker_for_model_attributes_models_to_their_company_not_their_host() {
    // Fireworks-hosted models still map to their real maker even though
    // they bill under the "fireworks" host provider.
    let cases = [
        ("aura-claude-opus-4-8", "Anthropic"),
        ("aura-gpt-5-5", "OpenAI"),
        ("accounts/fireworks/models/gpt-oss-120b", "OpenAI"),
        ("aura-gemini-3-1-pro", "Google"),
        ("accounts/fireworks/models/gemma-4-31b-it", "Google"),
        ("aura-grok-4-6", "xAI"),
        ("aura-grok-4-5", "xAI"),
        ("aura-grok-4-3", "xAI"),
        ("xai/grok-build-0.1", "xAI"),
        ("aura-deepseek-v4-pro", "DeepSeek AI"),
        ("aura-kimi-k3", "Moonshot AI"),
        ("accounts/fireworks/models/kimi-k2p6", "Moonshot AI"),
        ("accounts/fireworks/models/minimax-m3", "MiniMax"),
        ("accounts/fireworks/models/minimax-m2p7", "MiniMax"),
        ("accounts/fireworks/models/glm-5p1", "Z.ai"),
        ("accounts/fireworks/models/qwen3p6-plus", "Alibaba Cloud"),
    ];
    for (model, expected) in cases {
        assert_eq!(
            maker_for_model(model).map(|m| m.display_name()),
            Some(expected),
            "maker for {model}"
        );
    }
    assert_eq!(maker_for_model("totally-unknown-model"), None);
}

#[allow(
    clippy::too_many_lines,
    reason = "one assert per model ID the default table must hold"
)]
#[test]
fn default_pricing_config() {
    let config = PricingConfig::default();
    assert_eq!(config.z_credit_rate_usd, 0.01);
    assert!(config
        .llm_pricing
        .contains_key(&ModelKey::new("anthropic", "claude-sonnet-4-6")));
    assert!(config
        .llm_pricing
        .contains_key(&ModelKey::new("anthropic", "claude-sonnet-5")));
    assert!(config
        .llm_pricing
        .contains_key(&ModelKey::new("anthropic", "aura-claude-sonnet-5")));
    for model in [
        "claude-fable-5-1",
        "aura-claude-fable-5-1",
        "claude-mythos-5-1",
        "aura-claude-mythos-5-1",
    ] {
        assert!(
            config
                .llm_pricing
                .contains_key(&ModelKey::new("anthropic", model)),
            "missing fallback pricing for {model}"
        );
    }
    assert!(config
        .llm_pricing
        .contains_key(&ModelKey::new("anthropic", "claude-fable-5")));
    assert!(config
        .llm_pricing
        .contains_key(&ModelKey::new("anthropic", "aura-claude-fable-5")));
    assert!(config
        .llm_pricing
        .contains_key(&ModelKey::new("anthropic", "claude-opus-5-5")));
    assert!(config
        .llm_pricing
        .contains_key(&ModelKey::new("anthropic", "aura-claude-opus-5-5")));
    assert!(config
        .llm_pricing
        .contains_key(&ModelKey::new("anthropic", "claude-opus-5")));
    assert!(config
        .llm_pricing
        .contains_key(&ModelKey::new("anthropic", "claude-opus-4-6")));
    assert!(config
        .llm_pricing
        .contains_key(&ModelKey::new("anthropic", "claude-opus-4-7")));
    assert!(config
        .llm_pricing
        .contains_key(&ModelKey::new("anthropic", "claude-opus-4-8")));
    assert!(config
        .llm_pricing
        .contains_key(&ModelKey::new("anthropic", "aura-claude-opus-4-6")));
    assert!(config
        .llm_pricing
        .contains_key(&ModelKey::new("anthropic", "aura-claude-opus-4-7")));
    assert!(config
        .llm_pricing
        .contains_key(&ModelKey::new("anthropic", "aura-claude-opus-4-8")));
    assert!(config
        .llm_pricing
        .contains_key(&ModelKey::new("anthropic", "aura-claude-opus-5")));
    assert!(config
        .llm_pricing
        .contains_key(&ModelKey::new("openai", "aura-gpt-6-astra")));
    assert!(config
        .llm_pricing
        .contains_key(&ModelKey::new("openai", "aura-gpt-6-sol")));
    assert!(config
        .llm_pricing
        .contains_key(&ModelKey::new("openai", "aura-gpt-6-luna")));
    assert!(config
        .llm_pricing
        .contains_key(&ModelKey::new("openai", "aura-gpt-5-4")));
    assert!(config
        .llm_pricing
        .contains_key(&ModelKey::new("openai", "aura-gpt-5-5")));
    assert!(config
        .llm_pricing
        .contains_key(&ModelKey::new("xai", "aura-grok-4-7")));
    assert!(config
        .llm_pricing
        .contains_key(&ModelKey::new("xai", "grok-4.7")));
    assert!(config
        .llm_pricing
        .contains_key(&ModelKey::new("xai", "aura-grok-4-6")));
    assert!(config
        .llm_pricing
        .contains_key(&ModelKey::new("xai", "grok-4.6")));
    assert!(config
        .llm_pricing
        .contains_key(&ModelKey::new("xai", "aura-grok-4-5")));
    assert!(config
        .llm_pricing
        .contains_key(&ModelKey::new("xai", "grok-4.5")));
    assert!(config
        .llm_pricing
        .contains_key(&ModelKey::new("xai", "aura-grok-4-3")));
    assert!(config
        .llm_pricing
        .contains_key(&ModelKey::new("xai", "grok-4.3")));
    assert!(config
        .llm_pricing
        .contains_key(&ModelKey::new("xai", "aura-grok-build-0-1")));
    assert!(config
        .llm_pricing
        .contains_key(&ModelKey::new("xai", "xai/grok-build-0.1")));
    assert!(config
        .llm_pricing
        .contains_key(&ModelKey::new("deepseek", "aura-deepseek-v4-pro")));
    assert!(config
        .llm_pricing
        .contains_key(&ModelKey::new("deepseek", "deepseek-v4-flash")));
    assert!(config
        .llm_pricing
        .contains_key(&ModelKey::new("moonshot", "aura-kimi-k3")));
    assert!(config
        .llm_pricing
        .contains_key(&ModelKey::new("fireworks", "aura-kimi-k2-6")));
    assert!(config
        .llm_pricing
        .contains_key(&ModelKey::new("fireworks", "aura-kimi-k2-7-code")));
    assert!(config
        .llm_pricing
        .contains_key(&ModelKey::new("fireworks", "aura-oss-120b")));
    for model in [
        "aura-kimi-k2-7-code",
        "aura-minimax-m3",
        "aura-minimax-m2-7",
        "aura-glm-5-2",
        "aura-glm-5-1",
        "aura-qwen3-7-plus",
    ] {
        assert!(
            config
                .llm_pricing
                .contains_key(&ModelKey::new("fireworks", model)),
            "missing pricing for {model}"
        );
    }
    assert!(config.llm_pricing.contains_key(&ModelKey::new(
        "fireworks",
        "accounts/fireworks/models/kimi-k2p6"
    )));
    assert!(config.llm_pricing.contains_key(&ModelKey::new(
        "fireworks",
        "accounts/fireworks/models/kimi-k2p5-turbo"
    )));
    assert!(config.llm_pricing.contains_key(&ModelKey::new(
        "fireworks",
        "accounts/fireworks/routers/kimi-k2p6-turbo"
    )));
    assert!(config.llm_pricing.contains_key(&ModelKey::new(
        "fireworks",
        "accounts/fireworks/models/kimi-k2-thinking"
    )));
    assert!(config
        .llm_pricing
        .contains_key(&ModelKey::new("anthropic", "claude-3-5-sonnet")));
}
