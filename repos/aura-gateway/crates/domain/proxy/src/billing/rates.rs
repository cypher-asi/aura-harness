//! Per-provider, per-model token rates (cents per million tokens).

use super::CacheAwareRates;

/// Per-model rates for Moonshot's first-party OpenAI-compatible API.
///
/// Kimi K3 reports cached tokens within total prompt tokens and publishes
/// cache hits at $0.30/M versus $3.00/M for uncached input.
pub(super) fn moonshot_rates(model: &str) -> Option<CacheAwareRates> {
    let model = model.strip_prefix("moonshot/").unwrap_or(model);
    match model {
        "aura-kimi-k3" | "kimi-k3" => Some(CacheAwareRates {
            new_input_cents_per_million: 300.0,
            cache_write_input_cents_per_million: 300.0,
            cache_read_input_cents_per_million: 30.0,
            output_cents_per_million: 1500.0,
            input_tokens_is_new_only: false,
        }),
        _ => None,
    }
}

/// Per-model rates for xAI Grok chat models (cents per million tokens).
///
/// xAI publishes a discounted cached-input rate for Grok. It does not
/// publish a separate cache-write rate for these models, so cache writes use
/// the base input rate when reported.
pub(super) fn xai_rates(model: &str) -> Option<CacheAwareRates> {
    let model = model
        .strip_prefix("xai/")
        .or_else(|| model.strip_prefix("grok/"))
        .unwrap_or(model);
    match model {
        "aura-grok-4-7" | "grok-4.7" => Some(CacheAwareRates {
            new_input_cents_per_million: 200.0,
            cache_write_input_cents_per_million: 200.0,
            cache_read_input_cents_per_million: 50.0,
            output_cents_per_million: 600.0,
            input_tokens_is_new_only: false,
        }),
        "aura-grok-4-6" | "grok-4.6" => Some(CacheAwareRates {
            new_input_cents_per_million: 200.0,
            cache_write_input_cents_per_million: 200.0,
            cache_read_input_cents_per_million: 50.0,
            output_cents_per_million: 600.0,
            input_tokens_is_new_only: false,
        }),
        "aura-grok-4-5" | "grok-4.5" => Some(CacheAwareRates {
            new_input_cents_per_million: 200.0,
            cache_write_input_cents_per_million: 200.0,
            cache_read_input_cents_per_million: 30.0,
            output_cents_per_million: 600.0,
            input_tokens_is_new_only: false,
        }),
        "aura-grok-4-3" | "grok-4.3" => Some(CacheAwareRates {
            new_input_cents_per_million: 125.0,
            cache_write_input_cents_per_million: 125.0,
            cache_read_input_cents_per_million: 20.0,
            output_cents_per_million: 250.0,
            input_tokens_is_new_only: false,
        }),
        "aura-grok-build-0-1"
        | "grok-build-0.1"
        | "grok-code-fast"
        | "grok-code-fast-1"
        | "grok-code-fast-1-0825" => Some(CacheAwareRates {
            new_input_cents_per_million: 100.0,
            cache_write_input_cents_per_million: 100.0,
            cache_read_input_cents_per_million: 20.0,
            output_cents_per_million: 200.0,
            input_tokens_is_new_only: false,
        }),
        _ => None,
    }
}

/// Per-model rates for Google Gemini chat models (cents per million tokens),
/// matching both the `aura-gemini-*` aliases and the raw upstream model
/// names the streaming path may report. Gemini bills `promptTokenCount` as
/// the full prompt (cached tokens included), so `input_tokens_is_new_only`
/// is false; cached input is ~10% of the base input rate. Pro tiers use the
/// flat (<=200k prompt) rate.
pub(super) fn google_rates(model: &str) -> Option<CacheAwareRates> {
    let model = model.strip_prefix("google/").unwrap_or(model);
    match model {
        "aura-gemini-3-1-pro" | "gemini-3.1-pro-preview" => Some(CacheAwareRates {
            new_input_cents_per_million: 200.0,
            cache_write_input_cents_per_million: 200.0,
            cache_read_input_cents_per_million: 20.0,
            output_cents_per_million: 1200.0,
            input_tokens_is_new_only: false,
        }),
        "aura-gemini-3-5-flash" | "gemini-3.5-flash" => Some(CacheAwareRates {
            new_input_cents_per_million: 150.0,
            cache_write_input_cents_per_million: 150.0,
            cache_read_input_cents_per_million: 15.0,
            output_cents_per_million: 900.0,
            input_tokens_is_new_only: false,
        }),
        "aura-gemini-3-flash" | "gemini-3-flash-preview" => Some(CacheAwareRates {
            new_input_cents_per_million: 50.0,
            cache_write_input_cents_per_million: 50.0,
            cache_read_input_cents_per_million: 5.0,
            output_cents_per_million: 300.0,
            input_tokens_is_new_only: false,
        }),
        "aura-gemini-3-1-flash-lite" | "gemini-3.1-flash-lite" => Some(CacheAwareRates {
            new_input_cents_per_million: 25.0,
            cache_write_input_cents_per_million: 25.0,
            cache_read_input_cents_per_million: 2.5,
            output_cents_per_million: 150.0,
            input_tokens_is_new_only: false,
        }),
        "aura-gemini-2-5-pro" | "gemini-2.5-pro" => Some(CacheAwareRates {
            new_input_cents_per_million: 125.0,
            cache_write_input_cents_per_million: 125.0,
            cache_read_input_cents_per_million: 12.5,
            output_cents_per_million: 1000.0,
            input_tokens_is_new_only: false,
        }),
        "aura-gemini-2-5-flash" | "gemini-2.5-flash" => Some(CacheAwareRates {
            new_input_cents_per_million: 30.0,
            cache_write_input_cents_per_million: 30.0,
            cache_read_input_cents_per_million: 3.0,
            output_cents_per_million: 250.0,
            input_tokens_is_new_only: false,
        }),
        "aura-gemini-2-5-flash-lite" | "gemini-2.5-flash-lite" => Some(CacheAwareRates {
            new_input_cents_per_million: 10.0,
            cache_write_input_cents_per_million: 10.0,
            cache_read_input_cents_per_million: 1.0,
            output_cents_per_million: 40.0,
            input_tokens_is_new_only: false,
        }),
        _ => None,
    }
}

pub(super) fn anthropic_rates_on(model: &str, _date: chrono::NaiveDate) -> Option<CacheAwareRates> {
    let model = model.strip_prefix("anthropic/").unwrap_or(model);

    // Anthropic returns `input_tokens` as the new (uncached) portion only;
    // cache creation and cache read tokens are reported separately.
    // 5-minute ephemeral cache: write = 1.25× base input, read = 0.10× base input.
    match model {
        "claude-fable-5-1"
        | "aura-claude-fable-5-1"
        | "claude-mythos-5"
        | "claude-mythos-5-1"
        | "aura-claude-mythos-5-1" => Some(CacheAwareRates {
            new_input_cents_per_million: 1000.0,
            cache_write_input_cents_per_million: 1250.0,
            // Fable/Mythos 5.1 are the documented exception to Anthropic's
            // usual 0.10× cache-read multiplier: reads cost 0.025× input.
            cache_read_input_cents_per_million: 25.0,
            output_cents_per_million: 5000.0,
            input_tokens_is_new_only: true,
        }),
        "claude-fable-5" | "aura-claude-fable-5" => Some(CacheAwareRates {
            new_input_cents_per_million: 1000.0,
            cache_write_input_cents_per_million: 1250.0,
            cache_read_input_cents_per_million: 100.0,
            output_cents_per_million: 5000.0,
            input_tokens_is_new_only: true,
        }),
        "claude-opus-5-5" | "aura-claude-opus-5-5" => Some(CacheAwareRates {
            new_input_cents_per_million: 400.0,
            cache_write_input_cents_per_million: 500.0,
            cache_read_input_cents_per_million: 20.0,
            output_cents_per_million: 2000.0,
            input_tokens_is_new_only: true,
        }),
        "claude-opus-5"
        | "claude-opus-4-6"
        | "claude-opus-4-7"
        | "claude-opus-4-8"
        | "aura-claude-opus-5"
        | "aura-claude-opus-4-6"
        | "aura-claude-opus-4-7"
        | "aura-claude-opus-4-8" => Some(CacheAwareRates {
            new_input_cents_per_million: 500.0,
            cache_write_input_cents_per_million: 625.0,
            cache_read_input_cents_per_million: 50.0,
            output_cents_per_million: 2500.0,
            input_tokens_is_new_only: true,
        }),
        "claude-sonnet-4-6" | "aura-claude-sonnet-4-6" => Some(CacheAwareRates {
            new_input_cents_per_million: 300.0,
            cache_write_input_cents_per_million: 375.0,
            cache_read_input_cents_per_million: 30.0,
            output_cents_per_million: 1500.0,
            input_tokens_is_new_only: true,
        }),
        "claude-sonnet-5" | "aura-claude-sonnet-5" => Some(CacheAwareRates {
            new_input_cents_per_million: 200.0,
            cache_write_input_cents_per_million: 250.0,
            cache_read_input_cents_per_million: 20.0,
            output_cents_per_million: 1000.0,
            input_tokens_is_new_only: true,
        }),
        "claude-haiku-4-5" | "claude-haiku-4-5-20251001" | "aura-claude-haiku-4-5" => {
            Some(CacheAwareRates {
                new_input_cents_per_million: 100.0,
                cache_write_input_cents_per_million: 125.0,
                cache_read_input_cents_per_million: 10.0,
                output_cents_per_million: 500.0,
                input_tokens_is_new_only: true,
            })
        }
        _ => None,
    }
}

pub(super) fn deepseek_rates(model: &str) -> Option<CacheAwareRates> {
    let model = model.strip_prefix("deepseek/").unwrap_or(model);

    match model {
        "deepseek-v4-pro" => Some(CacheAwareRates {
            new_input_cents_per_million: 43.5,
            cache_write_input_cents_per_million: 43.5,
            cache_read_input_cents_per_million: 0.3625,
            output_cents_per_million: 87.0,
            input_tokens_is_new_only: false,
        }),
        "deepseek-v4-flash" | "deepseek-chat" | "deepseek-reasoner" => Some(CacheAwareRates {
            new_input_cents_per_million: 14.0,
            cache_write_input_cents_per_million: 14.0,
            cache_read_input_cents_per_million: 0.28,
            output_cents_per_million: 28.0,
            input_tokens_is_new_only: false,
        }),
        _ => None,
    }
}

pub(super) fn openai_rates(model: &str) -> Option<CacheAwareRates> {
    let model = model.strip_prefix("openai/").unwrap_or(model);

    match model {
        "aura-gpt-6-astra" | "gpt-6-astra" => Some(CacheAwareRates {
            new_input_cents_per_million: 1000.0,
            cache_write_input_cents_per_million: 1250.0,
            cache_read_input_cents_per_million: 100.0,
            output_cents_per_million: 5000.0,
            input_tokens_is_new_only: false,
        }),
        "aura-gpt-6-sol" | "gpt-6-sol" => Some(CacheAwareRates {
            new_input_cents_per_million: 200.0,
            cache_write_input_cents_per_million: 250.0,
            cache_read_input_cents_per_million: 20.0,
            output_cents_per_million: 1000.0,
            input_tokens_is_new_only: false,
        }),
        "aura-gpt-6-luna" | "gpt-6-luna" => Some(CacheAwareRates {
            new_input_cents_per_million: 10.0,
            cache_write_input_cents_per_million: 12.5,
            cache_read_input_cents_per_million: 1.0,
            output_cents_per_million: 50.0,
            input_tokens_is_new_only: false,
        }),
        "aura-gpt-5-6-sol" | "gpt-5.6" | "gpt-5.6-sol" => Some(CacheAwareRates {
            new_input_cents_per_million: 400.0,
            cache_write_input_cents_per_million: 500.0,
            cache_read_input_cents_per_million: 40.0,
            output_cents_per_million: 2000.0,
            input_tokens_is_new_only: false,
        }),
        "aura-gpt-5-6-terra" | "gpt-5.6-terra" => Some(CacheAwareRates {
            new_input_cents_per_million: 200.0,
            cache_write_input_cents_per_million: 250.0,
            cache_read_input_cents_per_million: 20.0,
            output_cents_per_million: 1200.0,
            input_tokens_is_new_only: false,
        }),
        "aura-gpt-5-6-luna" | "gpt-5.6-luna" => Some(CacheAwareRates {
            new_input_cents_per_million: 20.0,
            cache_write_input_cents_per_million: 25.0,
            cache_read_input_cents_per_million: 2.0,
            output_cents_per_million: 120.0,
            input_tokens_is_new_only: false,
        }),
        "aura-gpt-5-5" | "gpt-5.5" => Some(CacheAwareRates {
            new_input_cents_per_million: 500.0,
            cache_write_input_cents_per_million: 500.0,
            cache_read_input_cents_per_million: 50.0,
            output_cents_per_million: 3000.0,
            input_tokens_is_new_only: false,
        }),
        "aura-gpt-5-4" | "gpt-5.4" => Some(CacheAwareRates {
            new_input_cents_per_million: 250.0,
            cache_write_input_cents_per_million: 250.0,
            cache_read_input_cents_per_million: 25.0,
            output_cents_per_million: 1500.0,
            input_tokens_is_new_only: false,
        }),
        "aura-gpt-5-4-mini" | "gpt-5.4-mini" => Some(CacheAwareRates {
            new_input_cents_per_million: 75.0,
            cache_write_input_cents_per_million: 75.0,
            cache_read_input_cents_per_million: 7.5,
            output_cents_per_million: 450.0,
            input_tokens_is_new_only: false,
        }),
        "aura-gpt-5-4-nano" | "gpt-5.4-nano" => Some(CacheAwareRates {
            new_input_cents_per_million: 20.0,
            cache_write_input_cents_per_million: 20.0,
            cache_read_input_cents_per_million: 2.0,
            output_cents_per_million: 125.0,
            input_tokens_is_new_only: false,
        }),
        _ => None,
    }
}

pub(super) fn fireworks_rates(model: &str) -> Option<CacheAwareRates> {
    let model = model.strip_prefix("fireworks/").unwrap_or(model);

    // Fireworks normalizes through the OpenAI-shaped path, so `input_tokens`
    // is the total prompt size. Cached-input discounts are model-specific;
    // cache writes use the base input rate.
    match model {
        "aura-kimi-k3" | "accounts/fireworks/models/kimi-k3" => Some(CacheAwareRates {
            new_input_cents_per_million: 300.0,
            cache_write_input_cents_per_million: 300.0,
            cache_read_input_cents_per_million: 30.0,
            output_cents_per_million: 1500.0,
            input_tokens_is_new_only: false,
        }),
        "aura-kimi-k2-5" | "accounts/fireworks/models/kimi-k2p5" => Some(CacheAwareRates {
            new_input_cents_per_million: 60.0,
            cache_write_input_cents_per_million: 60.0,
            cache_read_input_cents_per_million: 10.0,
            output_cents_per_million: 300.0,
            input_tokens_is_new_only: false,
        }),
        "accounts/fireworks/models/kimi-k2p5-turbo"
        | "accounts/fireworks/routers/kimi-k2p5-turbo" => Some(CacheAwareRates {
            new_input_cents_per_million: 99.0,
            cache_write_input_cents_per_million: 99.0,
            cache_read_input_cents_per_million: 49.5,
            output_cents_per_million: 494.0,
            input_tokens_is_new_only: false,
        }),
        "aura-kimi-k2-6" | "accounts/fireworks/models/kimi-k2p6" => Some(CacheAwareRates {
            new_input_cents_per_million: 95.0,
            cache_write_input_cents_per_million: 95.0,
            cache_read_input_cents_per_million: 16.0,
            output_cents_per_million: 400.0,
            input_tokens_is_new_only: false,
        }),
        // Kimi K2.7 Code — Moonshot's coding variant. Input/output match
        // K2.6's published rates; the cache-hit rate is its own $0.19/1M.
        "aura-kimi-k2-7-code" | "accounts/fireworks/models/kimi-k2p7-code" => {
            Some(CacheAwareRates {
                new_input_cents_per_million: 95.0,
                cache_write_input_cents_per_million: 95.0,
                cache_read_input_cents_per_million: 19.0,
                output_cents_per_million: 400.0,
                input_tokens_is_new_only: false,
            })
        }
        "accounts/fireworks/models/kimi-k2p6-turbo"
        | "accounts/fireworks/routers/kimi-k2p6-turbo" => Some(CacheAwareRates {
            new_input_cents_per_million: 200.0,
            cache_write_input_cents_per_million: 200.0,
            cache_read_input_cents_per_million: 100.0,
            output_cents_per_million: 800.0,
            input_tokens_is_new_only: false,
        }),
        "accounts/fireworks/models/kimi-k2-thinking"
        | "accounts/fireworks/models/kimi-k2-instruct-0905" => Some(CacheAwareRates {
            new_input_cents_per_million: 60.0,
            cache_write_input_cents_per_million: 60.0,
            cache_read_input_cents_per_million: 30.0,
            output_cents_per_million: 250.0,
            input_tokens_is_new_only: false,
        }),
        "aura-oss-120b" | "accounts/fireworks/models/gpt-oss-120b" => Some(CacheAwareRates {
            new_input_cents_per_million: 15.0,
            cache_write_input_cents_per_million: 15.0,
            cache_read_input_cents_per_million: 1.5,
            output_cents_per_million: 60.0,
            input_tokens_is_new_only: false,
        }),
        // DeepSeek V4 models are served via Fireworks, so they bill under the
        // "fireworks" provider. These are Fireworks' published hosted rates;
        // the standard markup is applied by `cache_aware_cost_cents`.
        "aura-deepseek-v4-pro"
        | "accounts/fireworks/models/deepseek-v4-pro"
        | "accounts/fireworks/models/deepseek-v4-pro-0813" => Some(CacheAwareRates {
            new_input_cents_per_million: 132.0,
            cache_write_input_cents_per_million: 132.0,
            cache_read_input_cents_per_million: 4.4,
            output_cents_per_million: 396.0,
            input_tokens_is_new_only: false,
        }),
        "aura-deepseek-v4-flash"
        | "accounts/fireworks/models/deepseek-v4-flash"
        | "accounts/fireworks/models/deepseek-v4-flash-0731" => Some(CacheAwareRates {
            new_input_cents_per_million: 22.0,
            cache_write_input_cents_per_million: 22.0,
            cache_read_input_cents_per_million: 0.7,
            output_cents_per_million: 66.0,
            input_tokens_is_new_only: false,
        }),
        "aura-minimax-m3" | "accounts/fireworks/models/minimax-m3" => Some(CacheAwareRates {
            new_input_cents_per_million: 30.0,
            cache_write_input_cents_per_million: 30.0,
            cache_read_input_cents_per_million: 6.0,
            output_cents_per_million: 120.0,
            input_tokens_is_new_only: false,
        }),
        "aura-minimax-m2-7" | "accounts/fireworks/models/minimax-m2p7" => Some(CacheAwareRates {
            new_input_cents_per_million: 30.0,
            cache_write_input_cents_per_million: 30.0,
            cache_read_input_cents_per_million: 6.0,
            output_cents_per_million: 120.0,
            input_tokens_is_new_only: false,
        }),
        "aura-glm-5-1" | "accounts/fireworks/models/glm-5p1" => Some(CacheAwareRates {
            new_input_cents_per_million: 140.0,
            cache_write_input_cents_per_million: 140.0,
            cache_read_input_cents_per_million: 26.0,
            output_cents_per_million: 440.0,
            input_tokens_is_new_only: false,
        }),
        "aura-glm-5-2" | "accounts/fireworks/models/glm-5p2" => Some(CacheAwareRates {
            new_input_cents_per_million: 140.0,
            cache_write_input_cents_per_million: 140.0,
            cache_read_input_cents_per_million: 14.0,
            output_cents_per_million: 440.0,
            input_tokens_is_new_only: false,
        }),
        "aura-qwen3-6-plus" | "accounts/fireworks/models/qwen3p6-plus" => Some(CacheAwareRates {
            new_input_cents_per_million: 50.0,
            cache_write_input_cents_per_million: 50.0,
            cache_read_input_cents_per_million: 10.0,
            output_cents_per_million: 300.0,
            input_tokens_is_new_only: false,
        }),
        "aura-qwen3-7-plus" | "accounts/fireworks/models/qwen3p7-plus" => Some(CacheAwareRates {
            new_input_cents_per_million: 40.0,
            cache_write_input_cents_per_million: 40.0,
            cache_read_input_cents_per_million: 8.0,
            output_cents_per_million: 160.0,
            input_tokens_is_new_only: false,
        }),
        _ => None,
    }
}
