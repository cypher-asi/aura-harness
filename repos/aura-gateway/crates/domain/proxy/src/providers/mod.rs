//! Provider resolution — maps model names to LLM providers.

use reqwest::header::{HeaderMap, HeaderValue};
use serde_json::Value;

mod aliases;

use self::aliases::aura_model_alias;

const ANTHROPIC_BETA_HEADER: &str = "anthropic-beta";
const PROMPT_CACHING_BETA: &str = "prompt-caching-2024-07-31";
const COMPUTER_USE_BETA: &str = "computer-use-2025-01-24";

/// Supported LLM providers.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Provider {
    Anthropic,
    OpenAi,
    Xai,
    Moonshot,
    Fireworks,
    DeepSeek,
    Google,
}

impl Provider {
    /// Provider name string for billing/stats.
    pub fn name(&self) -> &'static str {
        match self {
            Provider::Anthropic => "anthropic",
            Provider::OpenAi => "openai",
            Provider::Xai => "xai",
            Provider::Moonshot => "moonshot",
            Provider::Fireworks => "fireworks",
            Provider::DeepSeek => "deepseek",
            Provider::Google => "google",
        }
    }
}

/// The company that *makes* a model (its research lab / vendor), as shown
/// to users in the model picker.
///
/// Deliberately distinct from [`Provider`], which identifies the upstream
/// host we actually call: e.g. DeepSeek, Qwen, MiniMax and GLM are all
/// served via `Provider::Fireworks` yet are made by four different
/// companies.
///
/// The display strings returned by [`Maker::display_name`] are the
/// canonical company labels and MUST stay in sync with aura-os
/// `MODEL_VENDOR_LABELS` (`interface/src/constants/models.ts`) and the
/// z-billing `Maker` enum. These three repos share no code, so the set is
/// duplicated and kept aligned by hand.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Maker {
    /// Anthropic (Claude).
    Anthropic,
    /// OpenAI (GPT, o-series, GPT-OSS).
    OpenAi,
    /// Google (Gemini, Gemma).
    Google,
    /// xAI (Grok).
    Xai,
    /// DeepSeek AI.
    DeepSeek,
    /// Moonshot AI (Kimi).
    Moonshot,
    /// MiniMax.
    MiniMax,
    /// Z.ai / Zhipu AI (GLM).
    Zai,
    /// Alibaba Cloud (Qwen / Tongyi).
    Alibaba,
}

impl Maker {
    /// Human-facing company name shown in the model picker.
    pub fn display_name(&self) -> &'static str {
        match self {
            Maker::Anthropic => "Anthropic",
            Maker::OpenAi => "OpenAI",
            Maker::Google => "Google",
            Maker::Xai => "xAI",
            Maker::DeepSeek => "DeepSeek AI",
            Maker::Moonshot => "Moonshot AI",
            Maker::MiniMax => "MiniMax",
            Maker::Zai => "Z.ai",
            Maker::Alibaba => "Alibaba Cloud",
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ResolvedModel<'a> {
    pub requested_model: &'a str,
    pub upstream_model: &'a str,
    pub provider: Provider,
}

fn infer_provider(model: &str) -> Option<Provider> {
    if model.starts_with("claude") {
        Some(Provider::Anthropic)
    } else if model.starts_with("gpt")
        || model.starts_with("o1")
        || model.starts_with("o3")
        || model.starts_with("o4")
        || model.starts_with("codex")
    {
        Some(Provider::OpenAi)
    } else if model.starts_with("grok") {
        Some(Provider::Xai)
    } else if model == "kimi-k3" {
        Some(Provider::Moonshot)
    } else if model.starts_with("deepseek-v4")
        || model == "deepseek-chat"
        || model == "deepseek-reasoner"
    {
        Some(Provider::DeepSeek)
    } else if model.starts_with("gemini") {
        Some(Provider::Google)
    } else {
        None
    }
}

/// Resolve an Aura or upstream model name into its upstream provider/model pair.
pub fn resolve_model(model: &str) -> Option<ResolvedModel<'_>> {
    if let Some(alias) = aura_model_alias(model) {
        return Some(alias);
    }

    infer_provider(model).map(|provider| ResolvedModel {
        requested_model: model,
        upstream_model: model,
        provider,
    })
}

/// Resolve a model name to its provider.
pub fn resolve_provider(model: &str) -> Option<Provider> {
    resolve_model(model).map(|resolved| resolved.provider)
}

/// Resolve a model name to the company that makes it.
///
/// Resolves through [`resolve_model`] first so both Aura aliases
/// (`aura-…`) and raw upstream names map correctly — including
/// Fireworks-hosted `accounts/<org>/models/<name>` paths, whose host
/// (`Provider::Fireworks`) says nothing about who built the model.
/// Returns `None` for unrecognized models.
pub fn model_maker(model: &str) -> Option<Maker> {
    let upstream = resolve_model(model)
        .map(|resolved| resolved.upstream_model)
        .unwrap_or(model);
    // Reduce Fireworks-style "accounts/<org>/models/<name>" paths to the
    // bare model name so the checks below match on the model, not the host.
    let name = upstream.rsplit('/').next().unwrap_or(upstream);
    let maker = if name.contains("claude") {
        Maker::Anthropic
    } else if name.starts_with("gpt")
        || name.starts_with("o1")
        || name.starts_with("o3")
        || name.starts_with("o4")
        || name.starts_with("codex")
        || name.contains("oss")
    {
        Maker::OpenAi
    } else if name.contains("gemini") || name.contains("gemma") {
        Maker::Google
    } else if name.contains("grok") {
        Maker::Xai
    } else if name.contains("deepseek") {
        Maker::DeepSeek
    } else if name.contains("kimi") {
        Maker::Moonshot
    } else if name.contains("minimax") {
        Maker::MiniMax
    } else if name.contains("glm") {
        Maker::Zai
    } else if name.contains("qwen") {
        Maker::Alibaba
    } else {
        return None;
    };
    Some(maker)
}

/// Which OpenAI HTTP surface a request should use.
///
/// OpenAI's `/v1/chat/completions` rejects requests that combine function
/// `tools` with `reasoning_effort` for the gpt-5 family ("Please use
/// /v1/responses instead"). The `/v1/responses` API supports tools +
/// reasoning together and is OpenAI's go-forward surface for tool use, so
/// any tool-bearing OpenAI request is routed through it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum OpenAiApi {
    ChatCompletions,
    Responses,
}

/// Decide which OpenAI-compatible surface an inbound `/v1/messages` request
/// maps to.
///
/// OpenAI and xAI both expose a Responses API. For OpenAI we use it when
/// Anthropic function tools are present. For xAI we use it for any tool
/// surface, including native server-side tools and Remote MCP servers, since
/// those are documented on the xAI Responses path.
pub fn openai_api_for_request(provider: Provider, request: &Value) -> OpenAiApi {
    let has_tools = request
        .get("tools")
        .and_then(Value::as_array)
        .is_some_and(|tools| !tools.is_empty());
    match provider {
        Provider::OpenAi if has_tools => OpenAiApi::Responses,
        Provider::Xai
            if has_tools
                || has_non_empty_array(request, "xai_tools")
                || has_non_empty_array(request, "server_tools")
                || has_non_empty_array(request, "xai_mcp_servers") =>
        {
            OpenAiApi::Responses
        }
        _ => OpenAiApi::ChatCompletions,
    }
}

fn has_non_empty_array(request: &Value, key: &str) -> bool {
    request
        .get(key)
        .and_then(Value::as_array)
        .is_some_and(|values| !values.is_empty())
}

/// Get the base URL for a provider's messages endpoint.
///
/// For OpenAI this returns the chat/completions surface; callers that may
/// need the Responses API should use [`openai_endpoint_url`] with the
/// [`OpenAiApi`] resolved from the request.
pub fn provider_url(provider: &Provider) -> &'static str {
    match provider {
        Provider::Anthropic => "https://api.anthropic.com/v1/messages",
        Provider::OpenAi => "https://api.openai.com/v1/chat/completions",
        Provider::Xai => "https://api.x.ai/v1/chat/completions",
        Provider::Moonshot => "https://api.moonshot.ai/v1/chat/completions",
        // Intentionally use the stateless chat completions path for Aura's OSS lane.
        // The gateway centrally avoids Fireworks surfaces that can retain conversation state.
        Provider::Fireworks => "https://api.fireworks.ai/inference/v1/chat/completions",
        Provider::DeepSeek => "https://api.deepseek.com/chat/completions",
        // Google encodes the model + streaming mode in the path, so callers
        // must use `google_endpoint_url` instead. This base is returned only
        // to keep the match exhaustive.
        Provider::Google => "https://generativelanguage.googleapis.com/v1beta",
    }
}

/// Google Generative Language endpoint for a Gemini chat request.
///
/// Unlike the other providers, Gemini puts the upstream model and the
/// streaming mode in the URL path (`:generateContent` vs
/// `:streamGenerateContent?alt=sse`) rather than the request body.
pub fn google_endpoint_url(upstream_model: &str, streaming: bool) -> String {
    let method = if streaming {
        "streamGenerateContent?alt=sse"
    } else {
        "generateContent"
    };
    format!("https://generativelanguage.googleapis.com/v1beta/models/{upstream_model}:{method}")
}

/// Get the OpenAI endpoint URL for the given API surface.
pub fn openai_endpoint_url(api: OpenAiApi) -> &'static str {
    match api {
        OpenAiApi::ChatCompletions => "https://api.openai.com/v1/chat/completions",
        OpenAiApi::Responses => "https://api.openai.com/v1/responses",
    }
}

/// Get the xAI endpoint URL for the given OpenAI-compatible API surface.
pub fn xai_endpoint_url(api: OpenAiApi) -> &'static str {
    match api {
        OpenAiApi::ChatCompletions => "https://api.x.ai/v1/chat/completions",
        OpenAiApi::Responses => "https://api.x.ai/v1/responses",
    }
}

/// Get the maximum context window size for a model (in tokens).
pub fn max_context_tokens(model: &str) -> u64 {
    let resolved_model = resolve_model(model)
        .map(|resolved| resolved.upstream_model)
        .unwrap_or(model);
    match resolved_model {
        // Anthropic
        m if m.starts_with("claude-fable-5") => 1_000_000,
        m if m.starts_with("claude-mythos-5") => 1_000_000,
        m if m.starts_with("claude-opus-5") => 1_000_000,
        m if m.starts_with("claude-opus-4") => 1_000_000,
        m if m.starts_with("claude-sonnet-5") => 1_000_000,
        m if m.starts_with("claude-sonnet-4") => 1_000_000,
        m if m.starts_with("claude-haiku-4") => 200_000,
        m if m.starts_with("claude-3-5") => 200_000,
        m if m.starts_with("claude-3") => 200_000,
        m if m.starts_with("claude") => 200_000,
        // OpenAI
        m if m.starts_with("gpt-6") => 1_050_000,
        m if m.starts_with("gpt-5.6") => 1_050_000,
        "gpt-5.5" => 1_050_000,
        "gpt-5.4" => 1_050_000,
        "gpt-5.4-mini" => 400_000,
        "gpt-5.4-nano" => 400_000,
        // xAI
        "grok-4.7" | "grok-4.6" => 500_000,
        "grok-4.5" => 500_000,
        "grok-4.3" => 1_000_000,
        "grok-build-0.1" | "grok-code-fast" | "grok-code-fast-1" | "grok-code-fast-1-0825" => {
            256_000
        }
        // Moonshot
        "kimi-k3" => 1_048_576,
        "gpt-4.1" => 1_047_576,
        m if m.starts_with("gpt-4o") => 128_000,
        m if m.starts_with("gpt-4-turbo") => 128_000,
        m if m.starts_with("gpt-4") => 8_192,
        m if m.starts_with("gpt-3.5") => 16_385,
        m if m.starts_with("o1") => 200_000,
        m if m.starts_with("o3") => 200_000,
        m if m.starts_with("o4") => 200_000,
        m if m.starts_with("codex") => 200_000,
        // Fireworks OSS
        "accounts/fireworks/models/kimi-k2p5" => 262_144,
        "accounts/fireworks/models/kimi-k2p6" => 262_144,
        "accounts/fireworks/models/kimi-k2p7-code" => 262_144,
        "accounts/fireworks/models/kimi-k3" => 1_048_576,
        "accounts/fireworks/models/gpt-oss-120b" => 131_072,
        "accounts/fireworks/models/qwen2p5-coder-7b" => 32_768,
        "accounts/fireworks/models/minimax-m3" => 512_000,
        "accounts/fireworks/models/minimax-m2p7" => 196_608,
        "accounts/fireworks/models/glm-5p1" => 202_752,
        "accounts/fireworks/models/glm-5p2" => 1_048_576,
        "accounts/fireworks/models/qwen3p6-plus" => 262_144,
        "accounts/fireworks/models/qwen3p7-plus" => 262_144,
        // DeepSeek V4 via Fireworks
        "accounts/fireworks/models/deepseek-v4-pro"
        | "accounts/fireworks/models/deepseek-v4-pro-0813"
        | "accounts/fireworks/models/deepseek-v4-flash"
        | "accounts/fireworks/models/deepseek-v4-flash-0731" => 1_048_576,
        // DeepSeek V4 direct API
        "deepseek-v4-pro" | "deepseek-v4-flash" | "deepseek-chat" | "deepseek-reasoner" => {
            1_000_000
        }
        // Google Gemini — the 2.5 and 3 families expose a 1,048,576-token window.
        m if m.starts_with("gemini") => 1_048_576,
        _ => 200_000, // safe default
    }
}

/// Build provider-specific headers for the upstream request.
///
/// Returns None if the API key contains invalid header characters.
pub fn provider_headers(provider: &Provider, api_key: &str) -> Option<HeaderMap> {
    let mut headers = HeaderMap::new();
    match provider {
        Provider::Anthropic => {
            headers.insert("x-api-key", HeaderValue::from_str(api_key).ok()?);
            headers.insert("anthropic-version", HeaderValue::from_static("2023-06-01"));
            headers.insert(
                ANTHROPIC_BETA_HEADER,
                HeaderValue::from_static(PROMPT_CACHING_BETA),
            );
        }
        Provider::OpenAi | Provider::Xai | Provider::Moonshot | Provider::DeepSeek => {
            headers.insert(
                "authorization",
                HeaderValue::from_str(&format!("Bearer {api_key}")).ok()?,
            );
        }
        Provider::Fireworks => {
            headers.insert(
                "authorization",
                HeaderValue::from_str(&format!("Bearer {api_key}")).ok()?,
            );
        }
        Provider::Google => {
            // The Generative Language API authenticates with a bare API key
            // header rather than a Bearer token.
            headers.insert("x-goog-api-key", HeaderValue::from_str(api_key).ok()?);
        }
    }
    headers.insert("content-type", HeaderValue::from_static("application/json"));
    Some(headers)
}

/// Merge Anthropic beta tokens from an inbound proxy request into the
/// provider-bound header. Only beta programs the gateway explicitly supports
/// are forwarded; arbitrary client-supplied beta values are ignored.
pub fn merge_anthropic_beta_header(headers: &mut HeaderMap, inbound_beta: &str) -> Option<()> {
    let mut tokens = vec![PROMPT_CACHING_BETA.to_string()];
    for token in inbound_beta
        .split(',')
        .map(str::trim)
        .filter(|token| !token.is_empty())
    {
        if token == COMPUTER_USE_BETA && !tokens.iter().any(|existing| existing == token) {
            tokens.push(token.to_string());
        }
    }
    headers.insert(
        ANTHROPIC_BETA_HEADER,
        HeaderValue::from_str(&tokens.join(",")).ok()?,
    );
    Some(())
}

#[cfg(test)]
mod tests;
