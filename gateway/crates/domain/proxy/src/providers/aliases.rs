//! Aura model aliases (`aura-…`) mapped to their upstream provider/model.

use super::{Provider, ResolvedModel};

pub(super) fn aura_model_alias(model: &str) -> Option<ResolvedModel<'_>> {
    match model {
        "aura-claude-fable-5-1" => Some(ResolvedModel {
            requested_model: model,
            upstream_model: "claude-fable-5-1",
            provider: Provider::Anthropic,
        }),
        "aura-claude-mythos-5-1" => Some(ResolvedModel {
            requested_model: model,
            upstream_model: "claude-mythos-5",
            provider: Provider::Anthropic,
        }),
        "aura-claude-fable-5" => Some(ResolvedModel {
            requested_model: model,
            upstream_model: "claude-fable-5",
            provider: Provider::Anthropic,
        }),
        "aura-claude-opus-5-5" => Some(ResolvedModel {
            requested_model: model,
            upstream_model: "claude-opus-5-5",
            provider: Provider::Anthropic,
        }),
        "aura-claude-opus-5" => Some(ResolvedModel {
            requested_model: model,
            upstream_model: "claude-opus-5",
            provider: Provider::Anthropic,
        }),
        "aura-claude-opus-4-8" => Some(ResolvedModel {
            requested_model: model,
            upstream_model: "claude-opus-4-8",
            provider: Provider::Anthropic,
        }),
        "aura-claude-opus-4-7" => Some(ResolvedModel {
            requested_model: model,
            upstream_model: "claude-opus-4-7",
            provider: Provider::Anthropic,
        }),
        "aura-claude-opus-4-6" => Some(ResolvedModel {
            requested_model: model,
            upstream_model: "claude-opus-4-6",
            provider: Provider::Anthropic,
        }),
        "aura-claude-sonnet-4-6" => Some(ResolvedModel {
            requested_model: model,
            upstream_model: "claude-sonnet-4-6",
            provider: Provider::Anthropic,
        }),
        "aura-claude-sonnet-5" => Some(ResolvedModel {
            requested_model: model,
            upstream_model: "claude-sonnet-5",
            provider: Provider::Anthropic,
        }),
        "aura-claude-haiku-4-5" => Some(ResolvedModel {
            requested_model: model,
            upstream_model: "claude-haiku-4-5",
            provider: Provider::Anthropic,
        }),
        "aura-gpt-6-astra" => Some(ResolvedModel {
            requested_model: model,
            upstream_model: "gpt-6-astra",
            provider: Provider::OpenAi,
        }),
        "aura-gpt-6-sol" => Some(ResolvedModel {
            requested_model: model,
            upstream_model: "gpt-6-sol",
            provider: Provider::OpenAi,
        }),
        "aura-gpt-6-luna" => Some(ResolvedModel {
            requested_model: model,
            upstream_model: "gpt-6-luna",
            provider: Provider::OpenAi,
        }),
        "aura-gpt-5-6-sol" => Some(ResolvedModel {
            requested_model: model,
            upstream_model: "gpt-5.6-sol",
            provider: Provider::OpenAi,
        }),
        "aura-gpt-5-6-terra" => Some(ResolvedModel {
            requested_model: model,
            upstream_model: "gpt-5.6-terra",
            provider: Provider::OpenAi,
        }),
        "aura-gpt-5-6-luna" => Some(ResolvedModel {
            requested_model: model,
            upstream_model: "gpt-5.6-luna",
            provider: Provider::OpenAi,
        }),
        "aura-gpt-5-5" => Some(ResolvedModel {
            requested_model: model,
            upstream_model: "gpt-5.5",
            provider: Provider::OpenAi,
        }),
        "aura-gpt-5-4" => Some(ResolvedModel {
            requested_model: model,
            upstream_model: "gpt-5.4",
            provider: Provider::OpenAi,
        }),
        "aura-gpt-5-4-mini" => Some(ResolvedModel {
            requested_model: model,
            upstream_model: "gpt-5.4-mini",
            provider: Provider::OpenAi,
        }),
        "aura-gpt-5-4-nano" => Some(ResolvedModel {
            requested_model: model,
            upstream_model: "gpt-5.4-nano",
            provider: Provider::OpenAi,
        }),
        "aura-gpt-4.1" => Some(ResolvedModel {
            requested_model: model,
            upstream_model: "gpt-4.1",
            provider: Provider::OpenAi,
        }),
        "aura-o3" => Some(ResolvedModel {
            requested_model: model,
            upstream_model: "o3",
            provider: Provider::OpenAi,
        }),
        "aura-o4-mini" => Some(ResolvedModel {
            requested_model: model,
            upstream_model: "o4-mini",
            provider: Provider::OpenAi,
        }),
        "aura-grok-4-7" | "xai/grok-4.7" => Some(ResolvedModel {
            requested_model: model,
            upstream_model: "grok-4.7",
            provider: Provider::Xai,
        }),
        "aura-grok-4-6" | "xai/grok-4.6" => Some(ResolvedModel {
            requested_model: model,
            upstream_model: "grok-4.6",
            provider: Provider::Xai,
        }),
        "aura-grok-4-5" | "xai/grok-4.5" => Some(ResolvedModel {
            requested_model: model,
            upstream_model: "grok-4.5",
            provider: Provider::Xai,
        }),
        "aura-grok-4-3" => Some(ResolvedModel {
            requested_model: model,
            upstream_model: "grok-4.3",
            provider: Provider::Xai,
        }),
        "xai/grok-4.3" => Some(ResolvedModel {
            requested_model: model,
            upstream_model: "grok-4.3",
            provider: Provider::Xai,
        }),
        "aura-grok-build-0-1"
        | "xai/grok-build-0.1"
        | "xai/grok-code-fast"
        | "xai/grok-code-fast-1"
        | "xai/grok-code-fast-1-0825" => Some(ResolvedModel {
            requested_model: model,
            upstream_model: "grok-build-0.1",
            provider: Provider::Xai,
        }),
        // Fireworks keeps the undated DeepSeek V4 catalog entries visible even
        // after their serverless deployments are retired. Pin the live dated
        // revisions so picker requests do not fail with a misleading 404.
        // Provider::DeepSeek remains for raw first-party passthrough names (see
        // infer_provider).
        "aura-deepseek-v4-pro" => Some(ResolvedModel {
            requested_model: model,
            upstream_model: "accounts/fireworks/models/deepseek-v4-pro-0813",
            provider: Provider::Fireworks,
        }),
        "aura-deepseek-v4-flash" => Some(ResolvedModel {
            requested_model: model,
            upstream_model: "accounts/fireworks/models/deepseek-v4-flash-0731",
            provider: Provider::Fireworks,
        }),
        "deepseek/deepseek-v4-pro" => Some(ResolvedModel {
            requested_model: model,
            upstream_model: "accounts/fireworks/models/deepseek-v4-pro-0813",
            provider: Provider::Fireworks,
        }),
        "deepseek/deepseek-v4-flash" => Some(ResolvedModel {
            requested_model: model,
            upstream_model: "accounts/fireworks/models/deepseek-v4-flash-0731",
            provider: Provider::Fireworks,
        }),
        // The managed Kimi K3 uses Fireworks because that deployment is live
        // on Aura's shared account. Keep explicit Moonshot passthrough names
        // on Moonshot for callers that intentionally select that provider.
        "aura-kimi-k3" => Some(ResolvedModel {
            requested_model: model,
            upstream_model: "accounts/fireworks/models/kimi-k3",
            provider: Provider::Fireworks,
        }),
        "moonshot/kimi-k3" => Some(ResolvedModel {
            requested_model: model,
            upstream_model: "kimi-k3",
            provider: Provider::Moonshot,
        }),
        "aura-kimi-k2-5" => Some(ResolvedModel {
            requested_model: model,
            upstream_model: "accounts/fireworks/models/kimi-k2p5",
            provider: Provider::Fireworks,
        }),
        "aura-kimi-k2-6" => Some(ResolvedModel {
            requested_model: model,
            upstream_model: "accounts/fireworks/models/kimi-k2p6",
            provider: Provider::Fireworks,
        }),
        "aura-kimi-k2-7-code" => Some(ResolvedModel {
            requested_model: model,
            upstream_model: "accounts/fireworks/models/kimi-k2p7-code",
            provider: Provider::Fireworks,
        }),
        "aura-oss-120b" => Some(ResolvedModel {
            requested_model: model,
            upstream_model: "accounts/fireworks/models/gpt-oss-120b",
            provider: Provider::Fireworks,
        }),
        "aura-qwen2-5-coder-7b" => Some(ResolvedModel {
            requested_model: model,
            upstream_model: "accounts/fireworks/models/qwen2p5-coder-7b",
            provider: Provider::Fireworks,
        }),
        "aura-minimax-m3" => Some(ResolvedModel {
            requested_model: model,
            upstream_model: "accounts/fireworks/models/minimax-m3",
            provider: Provider::Fireworks,
        }),
        "aura-minimax-m2-7" => Some(ResolvedModel {
            requested_model: model,
            upstream_model: "accounts/fireworks/models/minimax-m2p7",
            provider: Provider::Fireworks,
        }),
        "aura-glm-5-1" => Some(ResolvedModel {
            requested_model: model,
            upstream_model: "accounts/fireworks/models/glm-5p1",
            provider: Provider::Fireworks,
        }),
        "aura-glm-5-2" => Some(ResolvedModel {
            requested_model: model,
            upstream_model: "accounts/fireworks/models/glm-5p2",
            provider: Provider::Fireworks,
        }),
        "aura-qwen3-6-plus" => Some(ResolvedModel {
            requested_model: model,
            upstream_model: "accounts/fireworks/models/qwen3p6-plus",
            provider: Provider::Fireworks,
        }),
        "aura-qwen3-7-plus" => Some(ResolvedModel {
            requested_model: model,
            upstream_model: "accounts/fireworks/models/qwen3p7-plus",
            provider: Provider::Fireworks,
        }),
        // Google Gemini chat models route directly through the Google
        // Generative Language API (`generativelanguage.googleapis.com`)
        // using the platform GOOGLE_API_KEY. Pro models map to their
        // current preview string; stable Flash/Flash-Lite tiers map to the
        // bare stable name.
        "aura-gemini-3-1-pro" => Some(ResolvedModel {
            requested_model: model,
            upstream_model: "gemini-3.1-pro-preview",
            provider: Provider::Google,
        }),
        "aura-gemini-3-5-flash" => Some(ResolvedModel {
            requested_model: model,
            upstream_model: "gemini-3.5-flash",
            provider: Provider::Google,
        }),
        "aura-gemini-3-flash" => Some(ResolvedModel {
            requested_model: model,
            upstream_model: "gemini-3-flash-preview",
            provider: Provider::Google,
        }),
        "aura-gemini-3-1-flash-lite" => Some(ResolvedModel {
            requested_model: model,
            upstream_model: "gemini-3.1-flash-lite",
            provider: Provider::Google,
        }),
        "aura-gemini-2-5-pro" => Some(ResolvedModel {
            requested_model: model,
            upstream_model: "gemini-2.5-pro",
            provider: Provider::Google,
        }),
        "aura-gemini-2-5-flash" => Some(ResolvedModel {
            requested_model: model,
            upstream_model: "gemini-2.5-flash",
            provider: Provider::Google,
        }),
        "aura-gemini-2-5-flash-lite" => Some(ResolvedModel {
            requested_model: model,
            upstream_model: "gemini-2.5-flash-lite",
            provider: Provider::Google,
        }),
        _ => None,
    }
}
