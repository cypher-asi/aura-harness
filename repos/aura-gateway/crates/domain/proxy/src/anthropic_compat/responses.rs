//! Anthropic `/v1/messages` <-> OpenAI / xAI Responses API translation.

use super::controls::{
    openai_reasoning_effort, xai_model_supports_reasoning_effort, xai_reasoning_effort,
};
use super::*;

/// Translate an inbound Anthropic `/v1/messages` request into an OpenAI
/// **Responses API** (`/v1/responses`) request body.
///
/// Used for OpenAI requests that carry function tools: chat/completions
/// rejects `tools` + `reasoning_effort` for the gpt-5 family, and the
/// Responses API is OpenAI's go-forward tool-use surface. The conversation
/// is replayed as `input` items (`message` + `function_call` +
/// `function_call_output`), tools use the flat Responses function shape,
/// and effort is carried as `reasoning.effort` (only when the request
/// actually requested an effort tier, so non-reasoning models such as
/// gpt-4.1 are not handed an invalid `reasoning` param).
pub fn anthropic_request_to_openai_responses(
    request: &Value,
    upstream_model: &str,
) -> Result<Value, String> {
    anthropic_request_to_responses(Provider::OpenAi, request, upstream_model)
}

pub fn anthropic_request_to_responses(
    provider: Provider,
    request: &Value,
    upstream_model: &str,
) -> Result<Value, String> {
    let request_messages = request
        .get("messages")
        .and_then(Value::as_array)
        .ok_or_else(|| "Anthropic request is missing messages array".to_string())?;

    let mut input: Vec<Value> = Vec::new();
    for message in request_messages {
        let role = message
            .get("role")
            .and_then(Value::as_str)
            .ok_or_else(|| "Anthropic message is missing role".to_string())?;
        let blocks = message_content_blocks(message.get("content"))?;
        match role {
            "user" => append_responses_user_items(&blocks, &mut input),
            "assistant" => append_responses_assistant_items(&blocks, &mut input),
            other => return Err(format!("Unsupported Anthropic role `{other}`")),
        }
    }

    // The Responses API retains conversation state server-side by default
    // (`store: true`). Force the stateless path to match the privacy
    // posture of the chat/completions lane.
    let mut upstream = json!({
        "model": upstream_model,
        "input": input,
        "store": false,
    });

    if let Some(system) = request.get("system") {
        let system_text = flatten_text_blocks(system);
        if !system_text.is_empty() {
            upstream["instructions"] = Value::String(system_text);
        }
    }

    if let Some(max_tokens) = request.get("max_tokens").and_then(Value::as_u64) {
        upstream["max_output_tokens"] = Value::from(max_tokens);
    }

    // Deliberately omit temperature/top_p: gpt-5 and o-series reasoning
    // models reject them on the Responses API.

    let is_streaming = request
        .get("stream")
        .and_then(Value::as_bool)
        .unwrap_or(false);
    if is_streaming {
        upstream["stream"] = Value::Bool(true);
    }

    let response_tools = responses_tools(provider, request)?;
    if !response_tools.is_empty() {
        upstream["tools"] = Value::Array(response_tools);
    }

    if let Some(tool_choice) = request.get("tool_choice").and_then(Value::as_object) {
        let mapped = match tool_choice.get("type").and_then(Value::as_str) {
            Some("auto") => Some(Value::String("auto".to_string())),
            Some("any") => Some(Value::String("required".to_string())),
            Some("none") => Some(Value::String("none".to_string())),
            Some("tool") => tool_choice.get("name").and_then(Value::as_str).map(|name| {
                json!({
                    "type": "function",
                    "name": name,
                })
            }),
            _ => None,
        };
        if let Some(value) = mapped {
            upstream["tool_choice"] = value;
        }
    }

    if let Some(tier) = request.get("reasoning_effort").and_then(Value::as_str) {
        if let Some(effort) = responses_reasoning_effort(provider, upstream_model, tier) {
            upstream["reasoning"] = json!({ "effort": effort });
        }
    }
    apply_openai_prompt_cache_controls(provider, upstream_model, request, &mut upstream);

    Ok(upstream)
}

fn responses_reasoning_effort(
    provider: Provider,
    upstream_model: &str,
    tier: &str,
) -> Option<&'static str> {
    match provider {
        Provider::Xai if xai_model_supports_reasoning_effort(upstream_model) => {
            xai_reasoning_effort(upstream_model, tier)
        }
        Provider::Xai => None,
        _ => openai_reasoning_effort(upstream_model, tier),
    }
}

fn responses_tools(provider: Provider, request: &Value) -> Result<Vec<Value>, String> {
    let mut tools = Vec::new();

    if let Some(request_tools) = request.get("tools").and_then(Value::as_array) {
        for tool in request_tools {
            if provider == Provider::Xai && is_xai_server_tool(tool) {
                tools.push(tool.clone());
            } else {
                let mut function = json!({
                    "type": "function",
                    "name": tool.get("name").and_then(Value::as_str).unwrap_or_default(),
                    "description": tool.get("description").and_then(Value::as_str).unwrap_or_default(),
                    "parameters": tool.get("input_schema").cloned().unwrap_or_else(|| json!({})),
                });
                // Anthropic schemas have optional properties. Responses must
                // not silently normalize those into required arguments.
                if provider == Provider::OpenAi || function["name"] == "assign" {
                    function["strict"] = json!(false);
                }
                tools.push(function);
            }
        }
    }

    if provider == Provider::Xai {
        for key in ["xai_tools", "server_tools"] {
            if let Some(server_tools) = request.get(key).and_then(Value::as_array) {
                for tool in server_tools {
                    if !is_xai_server_tool(tool) {
                        return Err(format!(
                            "xAI server-side tool entries in `{key}` require a supported `type`."
                        ));
                    }
                    tools.push(tool.clone());
                }
            }
        }
        if let Some(mcp_servers) = request.get("xai_mcp_servers").and_then(Value::as_array) {
            for server in mcp_servers {
                tools.push(xai_mcp_server_tool(server)?);
            }
        }
    }

    Ok(tools)
}

fn is_xai_server_tool(tool: &Value) -> bool {
    matches!(
        tool.get("type").and_then(Value::as_str),
        Some(
            "mcp"
                | "web_search"
                | "x_search"
                | "code_execution"
                | "code_interpreter"
                | "file_search"
                | "attachment_search"
                | "collections_search"
        )
    )
}

fn xai_mcp_server_tool(server: &Value) -> Result<Value, String> {
    let object = server
        .as_object()
        .ok_or_else(|| "`xai_mcp_servers` entries must be objects.".to_string())?;
    let server_url = object
        .get("server_url")
        .or_else(|| object.get("url"))
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|value| !value.is_empty())
        .ok_or_else(|| "`xai_mcp_servers` entries require `server_url`.".to_string())?;
    let server_label = object
        .get("server_label")
        .or_else(|| object.get("label"))
        .or_else(|| object.get("name"))
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|value| !value.is_empty())
        .ok_or_else(|| "`xai_mcp_servers` entries require `server_label`.".to_string())?;

    let mut tool = serde_json::Map::new();
    tool.insert("type".to_string(), Value::String("mcp".to_string()));
    tool.insert(
        "server_url".to_string(),
        Value::String(server_url.to_string()),
    );
    tool.insert(
        "server_label".to_string(),
        Value::String(server_label.to_string()),
    );
    for key in ["server_description", "authorization", "headers"] {
        if let Some(value) = object.get(key) {
            tool.insert(key.to_string(), value.clone());
        }
    }
    if let Some(allowed_tools) = object
        .get("allowed_tools")
        .or_else(|| object.get("allowedTools"))
        .cloned()
    {
        tool.insert("allowed_tools".to_string(), allowed_tools);
    }

    Ok(Value::Object(tool))
}

fn append_responses_user_items(blocks: &[Value], input: &mut Vec<Value>) {
    let mut content_parts: Vec<Value> = Vec::new();

    for block in blocks {
        match block.get("type").and_then(Value::as_str) {
            Some("text") => {
                let text = block
                    .get("text")
                    .and_then(Value::as_str)
                    .unwrap_or_default();
                content_parts.push(json!({ "type": "input_text", "text": text }));
            }
            Some("image") => {
                let source = block.get("source").unwrap_or(&Value::Null);
                let media_type = source
                    .get("media_type")
                    .and_then(Value::as_str)
                    .unwrap_or("image/png");
                let data = source
                    .get("data")
                    .and_then(Value::as_str)
                    .unwrap_or_default();
                content_parts.push(json!({
                    "type": "input_image",
                    "image_url": format!("data:{media_type};base64,{data}"),
                }));
            }
            Some("tool_result") => {
                // Flush any accumulated user content first so item ordering
                // matches the original message (tool outputs interleaved with
                // text stay in sequence).
                if !content_parts.is_empty() {
                    input.push(json!({
                        "role": "user",
                        "content": std::mem::take(&mut content_parts),
                    }));
                }
                input.push(json!({
                    "type": "function_call_output",
                    "call_id": block.get("tool_use_id").and_then(Value::as_str).unwrap_or_default(),
                    "output": stringify_tool_result_content(block.get("content")),
                }));
            }
            _ => {}
        }
    }

    if !content_parts.is_empty() {
        input.push(json!({
            "role": "user",
            "content": content_parts,
        }));
    }
}

fn append_responses_assistant_items(blocks: &[Value], input: &mut Vec<Value>) {
    let mut text_parts: Vec<String> = Vec::new();

    let flush_text = |text_parts: &mut Vec<String>, input: &mut Vec<Value>| {
        if !text_parts.is_empty() {
            input.push(json!({
                "role": "assistant",
                "content": [{
                    "type": "output_text",
                    "text": std::mem::take(text_parts).join("\n\n"),
                }],
            }));
        }
    };

    for block in blocks {
        match block.get("type").and_then(Value::as_str) {
            Some("text") => {
                if let Some(text) = block.get("text").and_then(Value::as_str) {
                    text_parts.push(text.to_string());
                }
            }
            Some("tool_use") => {
                flush_text(&mut text_parts, input);
                let arguments = block.get("input").cloned().unwrap_or_else(|| json!({}));
                input.push(json!({
                    "type": "function_call",
                    "call_id": block.get("id").and_then(Value::as_str).unwrap_or_default(),
                    "name": block.get("name").and_then(Value::as_str).unwrap_or_default(),
                    "arguments": arguments.to_string(),
                }));
            }
            _ => {}
        }
    }

    flush_text(&mut text_parts, input);
}

/// Translate a non-streaming OpenAI Responses API response into the
/// Anthropic `/v1/messages` response shape.
pub fn openai_responses_to_anthropic(
    response: &Value,
    requested_model: &str,
) -> Result<Value, String> {
    let output = response
        .get("output")
        .and_then(Value::as_array)
        .ok_or_else(|| "OpenAI Responses response is missing output".to_string())?;

    let mut content = Vec::new();
    let mut saw_function_call = false;

    for item in output {
        match item.get("type").and_then(Value::as_str) {
            Some("message") => {
                let text = item
                    .get("content")
                    .and_then(Value::as_array)
                    .map(|parts| {
                        parts
                            .iter()
                            .filter(|part| {
                                part.get("type").and_then(Value::as_str) == Some("output_text")
                            })
                            .filter_map(|part| part.get("text").and_then(Value::as_str))
                            .collect::<Vec<_>>()
                            .join("")
                    })
                    .unwrap_or_default();
                if !text.trim().is_empty() {
                    content.push(json!({ "type": "text", "text": text }));
                }
            }
            Some("function_call") => {
                saw_function_call = true;
                let arguments = item
                    .get("arguments")
                    .and_then(Value::as_str)
                    .unwrap_or("{}");
                let parsed_input = serde_json::from_str::<Value>(arguments)
                    .unwrap_or_else(|_| Value::String(arguments.to_string()));
                content.push(json!({
                    "type": "tool_use",
                    "id": item
                        .get("call_id")
                        .and_then(Value::as_str)
                        .or_else(|| item.get("id").and_then(Value::as_str))
                        .unwrap_or_default(),
                    "name": item.get("name").and_then(Value::as_str).unwrap_or_default(),
                    "input": parsed_input,
                }));
            }
            _ => {}
        }
    }

    let stop_reason = if saw_function_call {
        "tool_use"
    } else if response
        .pointer("/incomplete_details/reason")
        .and_then(Value::as_str)
        == Some("max_output_tokens")
    {
        "max_tokens"
    } else {
        "end_turn"
    };

    let usage = response.get("usage").cloned().unwrap_or_else(|| json!({}));
    let input_tokens = usage
        .get("input_tokens")
        .and_then(Value::as_u64)
        .unwrap_or(0);
    let output_tokens = usage
        .get("output_tokens")
        .and_then(Value::as_u64)
        .unwrap_or(0);
    let cache_read_input_tokens = usage
        .pointer("/input_tokens_details/cached_tokens")
        .and_then(Value::as_u64);
    let cache_creation_input_tokens = usage
        .pointer("/input_tokens_details/cache_write_tokens")
        .and_then(Value::as_u64);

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
