use serde_json::{json, Value};

use crate::google_compat;
use crate::providers::Provider;

mod chat;
mod controls;
mod responses;
mod validation;

use self::chat::{anthropic_request_to_openai, openai_response_to_anthropic};
use self::controls::{
    apply_openai_prompt_cache_controls, apply_reasoning_effort, remove_unsupported_openai_sampling,
};
pub use self::responses::{
    anthropic_request_to_openai_responses, anthropic_request_to_responses,
    openai_responses_to_anthropic,
};
use self::validation::{
    validate_fireworks_request, validate_moonshot_request, validate_openai_request,
};

#[cfg(test)]
#[path = "../anthropic_compat_kimi_tests.rs"]
mod kimi_tests;

pub fn validate_request(provider: Provider, request: &Value) -> Result<(), String> {
    match provider {
        Provider::Anthropic => Ok(()),
        // Gemini accepts the same content-block subset the OpenAI lane
        // validates (text/image/tool_result/tool_use) and uses
        // `reasoning_effort` rather than Anthropic `thinking`, so the shared
        // validator applies.
        Provider::OpenAi | Provider::Xai | Provider::DeepSeek | Provider::Google => {
            validate_openai_request(request)
        }
        Provider::Moonshot => validate_moonshot_request(request),
        Provider::Fireworks => validate_fireworks_request(request),
    }
}

pub fn request_to_upstream(
    provider: Provider,
    upstream_model: &str,
    request: &Value,
) -> Result<Value, String> {
    match provider {
        Provider::Anthropic => {
            let mut next = request.clone();
            next["model"] = Value::String(upstream_model.to_string());
            // Provider-neutral reasoning/cache hints are translated only
            // for OpenAI-family providers. Anthropic uses native
            // `output_config`/`thinking` and content-block `cache_control`,
            // so forwarding these unknown top-level keys would 400.
            if let Some(obj) = next.as_object_mut() {
                for key in [
                    "reasoning_effort",
                    "prompt_cache_key",
                    "prompt_cache_retention",
                ] {
                    obj.remove(key);
                }
            }
            Ok(next)
        }
        Provider::OpenAi | Provider::Xai | Provider::Fireworks | Provider::DeepSeek => {
            validate_request(provider, request)?;
            let mut upstream = anthropic_request_to_openai(request, upstream_model)?;
            apply_reasoning_effort(provider, upstream_model, request, &mut upstream);
            remove_unsupported_openai_sampling(provider, upstream_model, &mut upstream);
            apply_openai_prompt_cache_controls(provider, upstream_model, request, &mut upstream);
            Ok(upstream)
        }
        Provider::Moonshot => {
            validate_moonshot_request(request)?;
            let mut upstream = anthropic_request_to_openai(request, upstream_model)?;
            // K3 fixes these sampling values and rejects client overrides.
            // They must be omitted even when the Anthropic-compatible caller
            // supplied temperature/top_p.
            if let Some(object) = upstream.as_object_mut() {
                object.remove("temperature");
                object.remove("top_p");
            }
            apply_reasoning_effort(provider, upstream_model, request, &mut upstream);
            apply_openai_prompt_cache_controls(provider, upstream_model, request, &mut upstream);
            Ok(upstream)
        }
        Provider::Google => {
            validate_openai_request(request)?;
            google_compat::request_to_gemini(upstream_model, request)
        }
    }
}

pub fn response_from_upstream(
    provider: Provider,
    requested_model: &str,
    response: &Value,
) -> Result<Value, String> {
    match provider {
        Provider::Anthropic => {
            let mut next = response.clone();
            next["model"] = Value::String(requested_model.to_string());
            Ok(next)
        }
        Provider::Moonshot => openai_response_to_anthropic(response, requested_model, true),
        Provider::Fireworks if requested_model == "aura-kimi-k3" => {
            openai_response_to_anthropic(response, requested_model, true)
        }
        Provider::OpenAi | Provider::Xai | Provider::Fireworks | Provider::DeepSeek => {
            openai_response_to_anthropic(response, requested_model, false)
        }
        Provider::Google => google_compat::response_from_gemini(requested_model, response),
    }
}

pub fn extract_last_user_text(request: &Value) -> String {
    request
        .get("messages")
        .and_then(Value::as_array)
        .and_then(|messages| {
            messages
                .iter()
                .rfind(|message| message.get("role").and_then(Value::as_str) == Some("user"))
        })
        .map(|message| flatten_anthropic_content_text(message.get("content")))
        .unwrap_or_default()
}

pub fn extract_response_text(response: &Value) -> String {
    flatten_anthropic_content_text(response.get("content"))
}

fn message_content_blocks(content: Option<&Value>) -> Result<Vec<Value>, String> {
    match content {
        Some(Value::Array(blocks)) => Ok(blocks.clone()),
        Some(Value::String(text)) => Ok(vec![json!({
            "type": "text",
            "text": text,
        })]),
        Some(_) => Err("Anthropic message content must be a string or content array".to_string()),
        None => Err("Anthropic message is missing content".to_string()),
    }
}

fn flatten_anthropic_content_text(content: Option<&Value>) -> String {
    match content {
        Some(Value::String(text)) => text.trim().to_string(),
        Some(Value::Array(blocks)) => blocks
            .iter()
            .filter_map(extract_text_from_block)
            .map(|text| text.trim().to_string())
            .filter(|text| !text.is_empty())
            .collect::<Vec<_>>()
            .join("\n\n"),
        _ => String::new(),
    }
}

fn extract_text_from_block(block: &Value) -> Option<String> {
    block
        .get("text")
        .and_then(Value::as_str)
        .map(str::to_string)
        .or_else(|| {
            block
                .pointer("/text/value")
                .and_then(Value::as_str)
                .map(str::to_string)
        })
}

fn flatten_text_blocks(value: &Value) -> String {
    match value {
        Value::String(text) => text.trim().to_string(),
        Value::Array(blocks) => blocks
            .iter()
            .filter_map(extract_text_from_block)
            .map(|text| text.trim().to_string())
            .filter(|text| !text.is_empty())
            .collect::<Vec<_>>()
            .join("\n\n"),
        _ => String::new(),
    }
}

fn stringify_tool_result_content(content: Option<&Value>) -> String {
    match content {
        Some(Value::String(text)) => text.clone(),
        Some(Value::Array(_)) => {
            let text = flatten_anthropic_content_text(content);
            if text.is_empty() {
                serde_json::to_string(content.unwrap_or(&Value::Null)).unwrap_or_default()
            } else {
                text
            }
        }
        Some(other) => serde_json::to_string(other).unwrap_or_default(),
        None => String::new(),
    }
}

#[cfg(test)]
mod tests;
