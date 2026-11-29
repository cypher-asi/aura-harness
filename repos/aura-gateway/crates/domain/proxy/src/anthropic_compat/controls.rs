//! Provider-native reasoning effort, sampling and prompt-cache controls.

use super::*;

/// Translate the provider-neutral `reasoning_effort` tier carried on the
/// inbound `/v1/messages` body into each provider's native control.
///
/// `anthropic_request_to_openai` builds a fresh upstream object, so the
/// neutral hint never leaks through on its own — it is only attached
/// here, clamped to the values the target provider accepts:
/// - OpenAI GPT-5.4/5.5 models accept
///   `none`/`low`/`medium`/`high`/`xhigh`; GPT-5.6 adds `max`.
///   GPT-6 Sol/Luna retain that ladder, while Astra starts at `low`.
///   Aura's neutral `minimal` endpoint maps to `none`.
/// - xAI Grok 4.7/4.6 accept `low`/`medium`/`high`/`xhigh`; earlier reasoning
///   models accept `none`/`low`/`medium`/`high`. Neutral unsupported tiers
///   fold onto the nearest model-native value.
/// - Fireworks open-weight models (e.g. GPT-OSS) accept
///   `low`/`medium`/`high` (`minimal` folds to `low`).
/// - Moonshot Kimi K3 accepts `low`/`high`/`max`; neutral intermediate
///   tiers fold to the nearest supported native tier.
/// - DeepSeek has no discrete effort knob, so the hint is dropped.
pub(super) fn apply_reasoning_effort(
    provider: Provider,
    upstream_model: &str,
    request: &Value,
    upstream: &mut Value,
) {
    let Some(tier) = request.get("reasoning_effort").and_then(Value::as_str) else {
        return;
    };
    let mapped = match provider {
        Provider::OpenAi => openai_reasoning_effort(upstream_model, tier),
        Provider::Xai if xai_model_supports_reasoning_effort(upstream_model) => {
            xai_reasoning_effort(upstream_model, tier)
        }
        Provider::Xai => None,
        Provider::Moonshot => match tier.trim().to_ascii_lowercase().as_str() {
            "minimal" | "low" => Some("low"),
            "medium" | "high" | "xhigh" => Some("high"),
            "max" => Some("max"),
            _ => None,
        },
        Provider::Fireworks => {
            let is_kimi_k3 = upstream_model == "accounts/fireworks/models/kimi-k3";
            match tier.trim().to_ascii_lowercase().as_str() {
                "minimal" | "low" => Some("low"),
                "medium" => Some("medium"),
                "high" | "xhigh" => Some("high"),
                "max" if is_kimi_k3 => Some("max"),
                "max" => Some("high"),
                _ => None,
            }
        }
        // Gemini effort maps to a `thinkingConfig` budget inside
        // `google_compat`, never an OpenAI-style top-level field.
        Provider::Anthropic | Provider::DeepSeek | Provider::Google => None,
    };
    if let (Some(effort), Some(obj)) = (mapped, upstream.as_object_mut()) {
        obj.insert(
            "reasoning_effort".to_string(),
            Value::String(effort.to_string()),
        );
    }
}

pub(super) fn xai_model_supports_reasoning_effort(upstream_model: &str) -> bool {
    let model = upstream_model
        .strip_prefix("xai/")
        .or_else(|| upstream_model.strip_prefix("grok/"))
        .unwrap_or(upstream_model);
    model == "grok-4.7"
        || model == "grok-4.6"
        || model == "grok-4.5"
        || model == "grok-4.3"
        || model.starts_with("grok-4.20-multi-agent")
}

pub(super) fn xai_reasoning_effort(upstream_model: &str, tier: &str) -> Option<&'static str> {
    let model = upstream_model
        .strip_prefix("xai/")
        .or_else(|| upstream_model.strip_prefix("grok/"))
        .unwrap_or(upstream_model);
    let tier = tier.trim().to_ascii_lowercase();
    if matches!(model, "grok-4.7" | "grok-4.6") {
        return match tier.as_str() {
            "minimal" | "none" | "low" => Some("low"),
            "medium" => Some("medium"),
            "high" => Some("high"),
            "xhigh" | "max" => Some("xhigh"),
            _ => None,
        };
    }
    match tier.as_str() {
        "minimal" | "none" => Some("none"),
        "low" => Some("low"),
        "medium" => Some("medium"),
        "high" | "xhigh" | "max" => Some("high"),
        _ => None,
    }
}

/// Clamp Aura's provider-neutral effort tier to the values the selected
/// OpenAI model accepts. GPT-5.4/5.5 replaced `minimal` with `none` and
/// added `xhigh`; GPT-5.6 and GPT-6 add a distinct `max` tier above `xhigh`.
/// GPT-6 Astra does not expose `none`, so the neutral minimum maps to `low`.
/// Older models retain the legacy ladder.
pub(super) fn openai_reasoning_effort(upstream_model: &str, tier: &str) -> Option<&'static str> {
    let is_gpt_6_astra = upstream_model == "gpt-6-astra";
    let is_gpt_6 = upstream_model.starts_with("gpt-6");
    let is_gpt_5_6 = upstream_model.starts_with("gpt-5.6");
    let current_ladder = is_gpt_6
        || is_gpt_5_6
        || upstream_model.starts_with("gpt-5.4")
        || upstream_model.starts_with("gpt-5.5");
    match (
        current_ladder,
        is_gpt_6 || is_gpt_5_6,
        tier.trim().to_ascii_lowercase().as_str(),
    ) {
        (true, _, "minimal" | "none") if is_gpt_6_astra => Some("low"),
        (true, _, "minimal" | "none") => Some("none"),
        (true, _, "low") => Some("low"),
        (true, _, "medium") => Some("medium"),
        (true, _, "high") => Some("high"),
        (true, _, "xhigh") => Some("xhigh"),
        (true, true, "max") => Some("max"),
        (true, false, "max") => Some("xhigh"),
        (false, _, "minimal") => Some("minimal"),
        (false, _, "low") => Some("low"),
        (false, _, "medium") => Some("medium"),
        (false, _, "high" | "xhigh" | "max") => Some("high"),
        _ => None,
    }
}

/// GPT-6 reasoning requests reject sampling controls. Sol and Luna allow
/// them only when reasoning is explicitly disabled; Astra has no `none` tier.
pub(super) fn remove_unsupported_openai_sampling(
    provider: Provider,
    upstream_model: &str,
    upstream: &mut Value,
) {
    if provider != Provider::OpenAi || !upstream_model.starts_with("gpt-6") {
        return;
    }
    let reasoning_disabled =
        upstream.get("reasoning_effort").and_then(Value::as_str) == Some("none");
    if reasoning_disabled {
        return;
    }
    if let Some(object) = upstream.as_object_mut() {
        for key in ["temperature", "top_p", "logprobs", "top_logprobs"] {
            object.remove(key);
        }
    }
}

/// Preserve the cache controls the harness carries on its
/// Anthropic-compatible body. GPT-5.6 and later use a stable key plus a
/// 30-minute TTL in place of the legacy retention field.
/// GPT-5.5 accepts only 24-hour retention; GPT-5.4 also accepts in-memory
/// retention. Smaller 5.4 variants must not receive an unsupported value.
pub(super) fn apply_openai_prompt_cache_controls(
    provider: Provider,
    upstream_model: &str,
    request: &Value,
    upstream: &mut Value,
) {
    if !matches!(provider, Provider::OpenAi | Provider::Moonshot) {
        return;
    }
    let Some(object) = upstream.as_object_mut() else {
        return;
    };
    let cache_key = request
        .get("prompt_cache_key")
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|value| !value.is_empty());
    if let Some(key) = cache_key {
        object.insert(
            "prompt_cache_key".to_string(),
            Value::String(key.to_string()),
        );
    }

    // Kimi K3 uses automatic prompt caching and accepts the stable cache
    // key, but not OpenAI's retention/TTL controls.
    if provider == Provider::Moonshot {
        return;
    }

    if cache_key.is_some()
        && (upstream_model.starts_with("gpt-5.6") || upstream_model.starts_with("gpt-6"))
    {
        object.insert("prompt_cache_options".to_string(), json!({ "ttl": "30m" }));
        return;
    }

    let retention = request
        .get("prompt_cache_retention")
        .and_then(Value::as_str)
        .map(str::trim);
    let supported = match (upstream_model, retention) {
        ("gpt-5.5", Some("24h")) => Some("24h"),
        ("gpt-5.4", Some("24h")) => Some("24h"),
        ("gpt-5.4", Some("in_memory")) => Some("in_memory"),
        _ => None,
    };
    if let Some(retention) = supported {
        object.insert(
            "prompt_cache_retention".to_string(),
            Value::String(retention.to_string()),
        );
    }
}
