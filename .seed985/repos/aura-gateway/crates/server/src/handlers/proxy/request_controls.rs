//! Provider selection and per-provider request controls.

use super::*;

pub(super) fn provider_from_name(provider_name: &str) -> providers::Provider {
    match provider_name {
        "openai" => providers::Provider::OpenAi,
        "xai" => providers::Provider::Xai,
        "moonshot" => providers::Provider::Moonshot,
        "fireworks" => providers::Provider::Fireworks,
        "deepseek" => providers::Provider::DeepSeek,
        "google" => providers::Provider::Google,
        _ => providers::Provider::Anthropic,
    }
}

pub(super) fn apply_provider_request_controls(
    provider: providers::Provider,
    openai_api: providers::OpenAiApi,
    upstream_headers: &mut reqwest::header::HeaderMap,
    upstream_body: &mut serde_json::Value,
    session_ctx: Option<&storage::SessionContext>,
) {
    // The harness owns `prompt_cache_key` derivation and clamps it to
    // OpenAI's 64-char limit before threading it via the
    // `X-Aura-Prompt-Cache-Key` header. The router forwards that value
    // verbatim and never synthesizes its own (a router-built
    // org/project/agent/model key overran the 64-char limit and tripped
    // OpenAI's `invalid_request_error`). Moonshot and xAI Responses use
    // `prompt_cache_key`; xAI Chat Completions uses `x-grok-conv-id`.
    // When no key is threaded, the request simply goes out without one.
    let Some(cache_key) = session_ctx.and_then(|ctx| ctx.prompt_cache_key.as_deref()) else {
        return;
    };

    match (provider, openai_api) {
        (providers::Provider::OpenAi, _)
        | (providers::Provider::Moonshot, _)
        | (providers::Provider::Xai, providers::OpenAiApi::Responses) => {
            let Some(body) = upstream_body.as_object_mut() else {
                return;
            };
            body.entry("prompt_cache_key")
                .or_insert_with(|| serde_json::Value::String(cache_key.to_string()));
            let uses_30m_cache_ttl = provider == providers::Provider::OpenAi
                && body
                    .get("model")
                    .and_then(serde_json::Value::as_str)
                    .is_some_and(|model| {
                        model.starts_with("gpt-5.6") || model.starts_with("gpt-6")
                    });
            if uses_30m_cache_ttl {
                body.remove("prompt_cache_retention");
                body.entry("prompt_cache_options")
                    .or_insert_with(|| serde_json::json!({ "ttl": "30m" }));
            }
        }
        (providers::Provider::Xai, providers::OpenAiApi::ChatCompletions) => {
            if let Ok(value) = reqwest::header::HeaderValue::from_str(cache_key) {
                upstream_headers.insert(
                    reqwest::header::HeaderName::from_static("x-grok-conv-id"),
                    value,
                );
            }
        }
        _ => {}
    }
}

pub(super) fn set_anthropic_user_metadata(
    upstream_body: &mut serde_json::Value,
    user_id: &str,
) -> Result<(), AppError> {
    let body = upstream_body
        .as_object_mut()
        .ok_or_else(|| AppError::Internal("Anthropic request body must be an object".into()))?;
    body.insert(
        "metadata".to_string(),
        serde_json::json!({ "user_id": user_id }),
    );
    Ok(())
}
