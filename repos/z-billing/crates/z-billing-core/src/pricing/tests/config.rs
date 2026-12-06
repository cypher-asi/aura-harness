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

/// Model IDs the default table must price.
const DEFAULT_MODEL_IDS: &[(&str, &str)] = &[
    ("anthropic", "claude-sonnet-4-6"),
    ("anthropic", "claude-sonnet-5"),
    ("anthropic", "aura-claude-sonnet-5"),
    ("anthropic", "claude-fable-5"),
    ("anthropic", "aura-claude-fable-5"),
    ("anthropic", "claude-opus-5-5"),
    ("anthropic", "aura-claude-opus-5-5"),
    ("anthropic", "claude-opus-5"),
    ("anthropic", "claude-opus-4-6"),
    ("anthropic", "claude-opus-4-7"),
    ("anthropic", "claude-opus-4-8"),
    ("anthropic", "aura-claude-opus-4-6"),
    ("anthropic", "aura-claude-opus-4-7"),
    ("anthropic", "aura-claude-opus-4-8"),
    ("anthropic", "aura-claude-opus-5"),
    ("openai", "aura-gpt-6-astra"),
    ("openai", "aura-gpt-6-sol"),
    ("openai", "aura-gpt-6-luna"),
    ("openai", "aura-gpt-5-4"),
    ("openai", "aura-gpt-5-5"),
    ("xai", "aura-grok-4-7"),
    ("xai", "grok-4.7"),
    ("xai", "aura-grok-4-6"),
    ("xai", "grok-4.6"),
    ("xai", "aura-grok-4-5"),
    ("xai", "grok-4.5"),
    ("xai", "aura-grok-4-3"),
    ("xai", "grok-4.3"),
    ("xai", "aura-grok-build-0-1"),
    ("xai", "xai/grok-build-0.1"),
    ("deepseek", "aura-deepseek-v4-pro"),
    ("deepseek", "deepseek-v4-flash"),
    ("moonshot", "aura-kimi-k3"),
    ("fireworks", "aura-kimi-k2-6"),
    ("fireworks", "aura-kimi-k2-7-code"),
    ("fireworks", "aura-oss-120b"),
    ("fireworks", "accounts/fireworks/models/kimi-k2p6"),
    ("fireworks", "accounts/fireworks/models/kimi-k2p5-turbo"),
    ("fireworks", "accounts/fireworks/routers/kimi-k2p6-turbo"),
    ("fireworks", "accounts/fireworks/models/kimi-k2-thinking"),
    ("anthropic", "claude-3-5-sonnet"),
    ("anthropic", "claude-fable-5-1"),
    ("anthropic", "aura-claude-fable-5-1"),
    ("anthropic", "claude-mythos-5-1"),
    ("anthropic", "aura-claude-mythos-5-1"),
    ("fireworks", "aura-minimax-m3"),
    ("fireworks", "aura-minimax-m2-7"),
    ("fireworks", "aura-glm-5-2"),
    ("fireworks", "aura-glm-5-1"),
    ("fireworks", "aura-qwen3-7-plus"),
];

#[test]
fn default_pricing_config() {
    let config = PricingConfig::default();
    assert_eq!(config.z_credit_rate_usd, 0.01);
    for (provider, model) in DEFAULT_MODEL_IDS {
        assert!(
            config
                .llm_pricing
                .contains_key(&ModelKey::new(*provider, *model)),
            "missing pricing for {provider}/{model}"
        );
    }
}
