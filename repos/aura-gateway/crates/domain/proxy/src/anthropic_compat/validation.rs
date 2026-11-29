//! Validation of Anthropic requests bound for OpenAI-compatible upstreams.

use super::*;

pub(super) fn validate_openai_request(request: &Value) -> Result<(), String> {
    validate_openai_compatible_request(request, false)
}

pub(super) fn validate_moonshot_request(request: &Value) -> Result<(), String> {
    validate_openai_compatible_request(request, true)
}

pub(super) fn validate_fireworks_request(request: &Value) -> Result<(), String> {
    // The managed Kimi response adapters emit reasoning_content as thinking
    // blocks, just like the direct Moonshot lane. Accept that history on the
    // return trip, without enabling Anthropic thinking config or broadening
    // the content-block contract of other Fireworks models.
    let is_managed_kimi = request.get("model").and_then(Value::as_str) == Some("aura-kimi-k3");
    validate_openai_compatible_request(request, is_managed_kimi)?;
    if is_managed_kimi {
        for message in request["messages"].as_array().into_iter().flatten() {
            for block in message["content"].as_array().into_iter().flatten() {
                // Both Kimi response adapters mint this marker; foreign
                // Anthropic-signed thinking must not become Kimi reasoning.
                if block.get("type").and_then(Value::as_str) == Some("thinking")
                    && block.get("signature").and_then(Value::as_str) != Some("moonshot")
                {
                    return Err(
                        "Fireworks-backed Kimi models only support replaying Kimi reasoning blocks on /v1/messages"
                            .to_string(),
                    );
                }
            }
        }
    }
    validate_fireworks_privacy_policy(request)
}

fn validate_openai_compatible_request(
    request: &Value,
    allow_assistant_thinking_blocks: bool,
) -> Result<(), String> {
    if request.get("thinking").is_some() {
        return Err(
            "OpenAI-backed Aura models do not support Anthropic thinking on /v1/messages yet"
                .to_string(),
        );
    }

    validate_system_blocks(request.get("system"))?;
    validate_message_blocks(request.get("messages"), allow_assistant_thinking_blocks)?;

    Ok(())
}

fn validate_fireworks_privacy_policy(request: &Value) -> Result<(), String> {
    if request.get("store").is_some() {
        return Err(
            "Fireworks-backed Aura models do not allow request-level persistence controls on /v1/messages; Aura Router enforces the non-stored inference path centrally"
                .to_string(),
        );
    }

    if request.get("response_id").is_some() {
        return Err(
            "Fireworks-backed Aura models do not support response-state replay on /v1/messages; Aura Router uses stateless inference for privacy"
                .to_string(),
        );
    }

    Ok(())
}

fn validate_system_blocks(system: Option<&Value>) -> Result<(), String> {
    let Some(system) = system else {
        return Ok(());
    };

    match system {
        Value::String(_) => Ok(()),
        Value::Array(blocks) => {
            for block in blocks {
                let block_type = block
                    .get("type")
                    .and_then(Value::as_str)
                    .unwrap_or_default();
                if block_type != "text" {
                    return Err(format!(
                        "OpenAI-backed Aura models only support text system blocks on /v1/messages (got `{block_type}`)"
                    ));
                }
            }
            Ok(())
        }
        _ => Err("System prompt must be a string or content block array".to_string()),
    }
}

fn validate_message_blocks(
    messages: Option<&Value>,
    allow_assistant_thinking_blocks: bool,
) -> Result<(), String> {
    let messages = messages
        .and_then(Value::as_array)
        .ok_or_else(|| "Anthropic request is missing messages array".to_string())?;

    for (message_index, message) in messages.iter().enumerate() {
        let role = message
            .get("role")
            .and_then(Value::as_str)
            .ok_or_else(|| format!("Anthropic message {message_index} is missing role"))?;
        if !matches!(role, "user" | "assistant") {
            return Err(format!(
                "OpenAI-backed Aura models do not support Anthropic role `{role}`"
            ));
        }
        let blocks = match message.get("content") {
            Some(Value::String(_)) => continue,
            Some(Value::Array(blocks)) => blocks,
            Some(_) => {
                return Err(format!(
                    "Anthropic message {message_index} content must be a string or content array"
                ));
            }
            None => {
                return Err(format!(
                    "Anthropic message {message_index} is missing content"
                ));
            }
        };

        for block in blocks {
            let block_type = block
                .get("type")
                .and_then(Value::as_str)
                .unwrap_or_default();
            let supported = match role {
                "user" => matches!(block_type, "text" | "image" | "tool_result"),
                "assistant" => {
                    matches!(block_type, "text" | "tool_use")
                        || (allow_assistant_thinking_blocks && block_type == "thinking")
                }
                _ => false,
            };

            if !supported {
                return Err(format!(
                    "OpenAI-backed Aura models do not support `{block_type}` blocks for `{role}` messages on /v1/messages"
                ));
            }
        }
    }

    Ok(())
}
