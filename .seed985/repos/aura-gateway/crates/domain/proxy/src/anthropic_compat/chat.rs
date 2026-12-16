//! Anthropic `/v1/messages` <-> OpenAI-compatible chat-completions translation.

use super::*;

pub(super) fn anthropic_request_to_openai(
    request: &Value,
    upstream_model: &str,
) -> Result<Value, String> {
    let mut messages = Vec::new();

    if let Some(system) = request.get("system") {
        let system_text = flatten_text_blocks(system);
        if !system_text.is_empty() {
            messages.push(json!({
                "role": "system",
                "content": system_text,
            }));
        }
    }

    let request_messages = request
        .get("messages")
        .and_then(Value::as_array)
        .ok_or_else(|| "Anthropic request is missing messages array".to_string())?;

    for message in request_messages {
        let role = message
            .get("role")
            .and_then(Value::as_str)
            .ok_or_else(|| "Anthropic message is missing role".to_string())?;
        let blocks = message_content_blocks(message.get("content"))?;

        match role {
            "user" => append_user_messages(&blocks, &mut messages),
            "assistant" => messages.push(build_assistant_message(&blocks)),
            other => return Err(format!("Unsupported Anthropic role `{other}`")),
        }
    }

    let mut upstream = json!({
        "model": upstream_model,
        "messages": messages,
    });

    if let Some(max_tokens) = request.get("max_tokens").and_then(Value::as_u64) {
        upstream["max_completion_tokens"] = Value::from(max_tokens);
    }

    if let Some(temperature) = request.get("temperature").and_then(Value::as_f64) {
        upstream["temperature"] = Value::from(temperature);
    }

    if let Some(top_p) = request.get("top_p").and_then(Value::as_f64) {
        upstream["top_p"] = Value::from(top_p);
    }

    if let Some(stop_sequences) = request.get("stop_sequences").and_then(Value::as_array) {
        let stops = stop_sequences
            .iter()
            .filter_map(Value::as_str)
            .map(|value| Value::String(value.to_string()))
            .collect::<Vec<_>>();
        if !stops.is_empty() {
            upstream["stop"] = Value::Array(stops);
        }
    }

    let is_streaming = request
        .get("stream")
        .and_then(Value::as_bool)
        .unwrap_or(false);
    if is_streaming {
        upstream["stream"] = Value::Bool(true);
        let mut stream_options = request
            .get("stream_options")
            .and_then(Value::as_object)
            .cloned()
            .unwrap_or_default();
        stream_options.insert("include_usage".to_string(), Value::Bool(true));
        upstream["stream_options"] = Value::Object(stream_options);
    }

    if let Some(tools) = request.get("tools").and_then(Value::as_array) {
        if !tools.is_empty() {
            upstream["tools"] = Value::Array(
                tools.iter()
                    .map(|tool| {
                        json!({
                            "type": "function",
                            "function": {
                                "name": tool.get("name").and_then(Value::as_str).unwrap_or_default(),
                                "description": tool.get("description").and_then(Value::as_str).unwrap_or_default(),
                                "parameters": tool.get("input_schema").cloned().unwrap_or_else(|| json!({})),
                            }
                        })
                    })
                    .collect(),
            );
        }
    }

    if let Some(tool_choice) = request.get("tool_choice").and_then(Value::as_object) {
        let mapped = match tool_choice.get("type").and_then(Value::as_str) {
            Some("auto") => Some(Value::String("auto".to_string())),
            Some("any") => Some(Value::String("required".to_string())),
            Some("tool") => tool_choice.get("name").and_then(Value::as_str).map(|name| {
                json!({
                    "type": "function",
                    "function": { "name": name }
                })
            }),
            Some("none") => Some(Value::String("none".to_string())),
            _ => None,
        };
        if let Some(value) = mapped {
            upstream["tool_choice"] = value;
        }
    }

    Ok(upstream)
}

fn append_user_messages(blocks: &[Value], messages: &mut Vec<Value>) {
    if blocks
        .iter()
        .any(|block| block.get("type").and_then(Value::as_str) == Some("tool_result"))
    {
        append_mixed_user_and_tool_result_messages(blocks, messages);
        return;
    }

    append_non_tool_user_message(blocks, messages);
}

fn append_mixed_user_and_tool_result_messages(blocks: &[Value], messages: &mut Vec<Value>) {
    let mut user_blocks = Vec::new();

    for block in blocks {
        match block.get("type").and_then(Value::as_str) {
            Some("tool_result") => {
                let content = stringify_tool_result_content(block.get("content"));
                messages.push(json!({
                    "role": "tool",
                    "tool_call_id": block.get("tool_use_id").and_then(Value::as_str).unwrap_or_default(),
                    "content": content,
                }));
            }
            Some("text") | Some("image") => user_blocks.push(block.clone()),
            _ => {}
        }
    }

    append_non_tool_user_message(&user_blocks, messages);
}

fn append_non_tool_user_message(blocks: &[Value], messages: &mut Vec<Value>) {
    let mut text_parts: Vec<String> = Vec::new();
    let mut rich_parts: Vec<Value> = Vec::new();
    let mut has_images = false;

    for block in blocks {
        match block.get("type").and_then(Value::as_str) {
            Some("text") => {
                let text = block
                    .get("text")
                    .and_then(Value::as_str)
                    .unwrap_or_default()
                    .to_string();
                if has_images {
                    rich_parts.push(json!({ "type": "text", "text": text }));
                } else {
                    text_parts.push(text);
                }
            }
            Some("image") => {
                if !has_images {
                    for text in text_parts.drain(..) {
                        rich_parts.push(json!({ "type": "text", "text": text }));
                    }
                }
                has_images = true;
                let source = block.get("source").unwrap_or(&Value::Null);
                let media_type = source
                    .get("media_type")
                    .and_then(Value::as_str)
                    .unwrap_or("image/png");
                let data = source
                    .get("data")
                    .and_then(Value::as_str)
                    .unwrap_or_default();
                rich_parts.push(json!({
                    "type": "image_url",
                    "image_url": {
                        "url": format!("data:{media_type};base64,{data}")
                    }
                }));
            }
            _ => {}
        }
    }

    push_pending_user_message(&mut text_parts, &mut rich_parts, has_images, messages);
}

fn push_pending_user_message(
    text_parts: &mut Vec<String>,
    rich_parts: &mut Vec<Value>,
    has_images: bool,
    messages: &mut Vec<Value>,
) {
    if has_images {
        if !rich_parts.is_empty() {
            messages.push(json!({
                "role": "user",
                "content": Value::Array(std::mem::take(rich_parts)),
            }));
        }
        text_parts.clear();
        return;
    }

    let text = text_parts
        .iter()
        .map(|part| part.trim())
        .filter(|part| !part.is_empty())
        .collect::<Vec<_>>()
        .join("\n\n");
    if !text.is_empty() {
        messages.push(json!({
            "role": "user",
            "content": text,
        }));
    }
    text_parts.clear();
    rich_parts.clear();
}

fn build_assistant_message(blocks: &[Value]) -> Value {
    let mut reasoning_parts = Vec::new();
    let mut text_parts = Vec::new();
    let mut tool_calls = Vec::new();

    for block in blocks {
        match block.get("type").and_then(Value::as_str) {
            Some("thinking") => {
                if let Some(thinking) = block.get("thinking").and_then(Value::as_str) {
                    reasoning_parts.push(thinking.to_string());
                }
            }
            Some("text") => {
                if let Some(text) = block.get("text").and_then(Value::as_str) {
                    text_parts.push(text.to_string());
                }
            }
            Some("tool_use") => {
                let input = block.get("input").cloned().unwrap_or_else(|| json!({}));
                tool_calls.push(json!({
                    "id": block.get("id").and_then(Value::as_str).unwrap_or_default(),
                    "type": "function",
                    "function": {
                        "name": block.get("name").and_then(Value::as_str).unwrap_or_default(),
                        "arguments": input.to_string(),
                    }
                }));
            }
            _ => {}
        }
    }

    let mut message = json!({
        "role": "assistant",
        "content": if text_parts.is_empty() {
            Value::Null
        } else {
            Value::String(text_parts.join("\n\n"))
        },
    });

    if !tool_calls.is_empty() {
        message["tool_calls"] = Value::Array(tool_calls);
    }
    if !reasoning_parts.is_empty() {
        message["reasoning_content"] = Value::String(reasoning_parts.join(""));
    }

    message
}

pub(super) fn openai_response_to_anthropic(
    response: &Value,
    requested_model: &str,
    preserve_reasoning_content: bool,
) -> Result<Value, String> {
    let choice = response
        .get("choices")
        .and_then(Value::as_array)
        .and_then(|choices| choices.first())
        .ok_or_else(|| "OpenAI response is missing choices".to_string())?;
    let message = choice
        .get("message")
        .and_then(Value::as_object)
        .ok_or_else(|| "OpenAI response is missing message".to_string())?;

    let mut content = Vec::new();
    if preserve_reasoning_content {
        if let Some(reasoning) = message
            .get("reasoning_content")
            .and_then(Value::as_str)
            .filter(|reasoning| !reasoning.is_empty())
        {
            content.push(json!({
                "type": "thinking",
                "thinking": reasoning,
                // Moonshot has no Anthropic-style cryptographic thinking
                // signature. A stable marker lets Aura retain and replay this
                // block through its provider-neutral schema.
                "signature": "moonshot"
            }));
        }
    }
    if let Some(text) = extract_openai_text(message.get("content")) {
        if !text.trim().is_empty() {
            content.push(json!({
                "type": "text",
                "text": text,
            }));
        }
    }

    if let Some(tool_calls) = message.get("tool_calls").and_then(Value::as_array) {
        for tool_call in tool_calls {
            let arguments = tool_call
                .pointer("/function/arguments")
                .and_then(Value::as_str)
                .unwrap_or("{}");
            let parsed_input = serde_json::from_str::<Value>(arguments)
                .unwrap_or_else(|_| Value::String(arguments.to_string()));
            content.push(json!({
                "type": "tool_use",
                "id": tool_call.get("id").and_then(Value::as_str).unwrap_or_default(),
                "name": tool_call.pointer("/function/name").and_then(Value::as_str).unwrap_or_default(),
                "input": parsed_input,
            }));
        }
    }

    let stop_reason = match choice.get("finish_reason").and_then(Value::as_str) {
        Some("tool_calls") => "tool_use",
        Some("length") => "max_tokens",
        Some("stop") => "end_turn",
        Some("content_filter") => "end_turn",
        _ => "end_turn",
    };

    let usage = response.get("usage").cloned().unwrap_or_else(|| json!({}));
    let input_tokens = usage
        .get("prompt_tokens")
        .and_then(Value::as_u64)
        .unwrap_or(0);
    let output_tokens = usage
        .get("completion_tokens")
        .and_then(Value::as_u64)
        .unwrap_or(0);
    let cache_read_input_tokens = usage
        .get("prompt_cache_hit_tokens")
        .and_then(Value::as_u64)
        .or_else(|| usage.get("cached_tokens").and_then(Value::as_u64))
        .or_else(|| {
            usage
                .pointer("/prompt_tokens_details/cached_tokens")
                .and_then(Value::as_u64)
        });
    let cache_creation_input_tokens = usage
        .get("prompt_cache_miss_tokens")
        .and_then(Value::as_u64)
        .or_else(|| {
            usage
                .pointer("/prompt_tokens_details/cache_write_tokens")
                .and_then(Value::as_u64)
        });

    let cache_read_input_tokens = cache_read_input_tokens
        .or_else(|| usage.get("cache_read_input_tokens").and_then(Value::as_u64));
    let cache_creation_input_tokens = cache_creation_input_tokens.or_else(|| {
        usage
            .get("cache_creation_input_tokens")
            .and_then(Value::as_u64)
    });

    Ok(json!({
        "id": response.get("id").and_then(Value::as_str).unwrap_or_default(),
        "model": requested_model,
        "content": content,
        "stop_reason": stop_reason,
        "usage": {
            "input_tokens": input_tokens,
            "output_tokens": output_tokens,
            "cache_creation_input_tokens": cache_creation_input_tokens,
            "cache_read_input_tokens": cache_read_input_tokens,
        }
    }))
}

fn extract_openai_text(content: Option<&Value>) -> Option<String> {
    match content {
        Some(Value::String(text)) => Some(text.clone()),
        Some(Value::Array(parts)) => {
            let text = parts
                .iter()
                .filter_map(|part| {
                    part.get("text")
                        .and_then(Value::as_str)
                        .map(str::to_string)
                        .or_else(|| {
                            part.pointer("/text/value")
                                .and_then(Value::as_str)
                                .map(str::to_string)
                        })
                })
                .collect::<Vec<_>>()
                .join("\n\n");
            (!text.is_empty()).then_some(text)
        }
        _ => None,
    }
}

#[cfg(test)]
mod assignment_contract_tests {
    use super::*;

    #[test]
    fn assign_wire_preserves_optional_nullable_selectors() {
        let schema = json!({
            "type": "object",
            "properties": {
                "agent": {"type": ["string", "null"], "enum": ["researcher", null]},
                "to": {"type": ["string", "null"]},
                "subject": {"type": "string"},
                "prompt": {"type": "string"},
                "placement": {"type": "string", "enum": ["local", "cloud"]}
            },
            "required": ["subject", "prompt"],
            "additionalProperties": false
        });
        let request = json!({
            "tools": [{"name": "assign", "input_schema": schema}],
            "messages": [{"role": "user", "content": "Assign work"}]
        });

        for provider in [Provider::OpenAi, Provider::Xai] {
            let wire = anthropic_request_to_responses(provider, &request, "model").unwrap();
            assert_eq!(wire["tools"][0]["parameters"], schema);
            assert_eq!(wire["tools"][0]["strict"], false);
        }
        let chat = anthropic_request_to_openai(&request, "model").unwrap();
        assert_eq!(chat["tools"][0]["function"]["parameters"], schema);

        let gemini = google_compat::request_to_gemini("model", &request).unwrap();
        let declaration = &gemini["tools"][0]["functionDeclarations"][0];
        assert_eq!(declaration["parametersJsonSchema"], schema);
        assert!(declaration.get("parameters").is_none());

        let native = request_to_upstream(Provider::Anthropic, "model", &request).unwrap();
        assert_eq!(native["tools"][0]["input_schema"], schema);
    }
}
