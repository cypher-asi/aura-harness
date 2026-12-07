//! `ModelRequest` → Responses API body for a ChatGPT plan.
//!
//! The Codex backend rejects sampling and limit fields
//! (`max_output_tokens`, `temperature`, `top_p`, ...), and requires
//! `store: false` with streaming. Tools are flat functions.

use serde_json::{json, Map, Value};

use super::reasoning_items;
use crate::{cache_scope, ContentBlock, ModelRequest, Role, ToolChoice, ToolResultContent};

/// Build the JSON body for `POST /responses`.
pub(super) fn request_body(request: &ModelRequest) -> Value {
    let mut body = Map::new();
    body.insert("model".into(), json!(request.model.as_str()));
    let salt = request.cache_salt.as_deref();
    // OpenAI caches from the first token, so a salt opens the system
    // text; the preamble stays first because the plan requires it there.
    let system = cache_scope::opening(&request.system, salt);
    let instructions = match request.system_preamble.as_deref() {
        Some(preamble) if system.is_empty() => preamble.to_string(),
        Some(preamble) => format!("{preamble}\n\n{system}"),
        None => system.into_owned(),
    };
    if !instructions.is_empty() {
        body.insert("instructions".into(), json!(instructions));
    }
    body.insert("input".into(), Value::Array(input_items(request)));
    if !request.tools.is_empty() {
        body.insert("tools".into(), Value::Array(function_tools(request, salt)));
        body.insert("tool_choice".into(), tool_choice(&request.tool_choice));
        body.insert(
            "parallel_tool_calls".into(),
            json!(request.parallel_tool_use),
        );
    }
    body.insert("store".into(), json!(false));
    body.insert("stream".into(), json!(true));
    body.insert("include".into(), json!(["reasoning.encrypted_content"]));
    Value::Object(body)
}

/// Flat function tools. The cache salt closes the last description so
/// two scopes diverge before the first cached token of the tool list.
fn function_tools(request: &ModelRequest, salt: Option<&str>) -> Vec<Value> {
    let mut tools: Vec<Value> = request
        .tools
        .iter()
        .map(|tool| {
            json!({
                "type": "function",
                "name": tool.name,
                "description": tool.description,
                "parameters": tool.input_schema,
                // Aura's shared schemas use omitted optional fields and
                // serde defaults. Responses otherwise attempts strict-mode
                // normalization, making those fields mandatory (e.g. forcing
                // assign's `placement` even when `to` names an existing member).
                "strict": false,
            })
        })
        .collect();
    if let Some(last) = tools.last_mut() {
        let description = last["description"].as_str().unwrap_or("").to_string();
        last["description"] = json!(cache_scope::closing(&description, salt));
    }
    tools
}

fn tool_choice(choice: &ToolChoice) -> Value {
    match choice {
        ToolChoice::Auto => json!("auto"),
        ToolChoice::None => json!("none"),
        ToolChoice::Required => json!("required"),
        ToolChoice::Tool { name } => json!({"type": "function", "name": name}),
    }
}

fn input_items(request: &ModelRequest) -> Vec<Value> {
    let mut items = Vec::new();
    for message in &*request.messages {
        match message.role {
            Role::User => user_items(&message.content, &mut items),
            Role::Assistant => assistant_items(&message.content, &mut items),
        }
    }
    items
}

fn user_items(blocks: &[ContentBlock], items: &mut Vec<Value>) {
    let mut parts = Vec::new();
    for block in blocks {
        match block {
            ContentBlock::Text { text } => parts.push(json!({"type": "input_text", "text": text})),
            ContentBlock::Image { source } => parts.push(json!({
                "type": "input_image",
                "image_url": format!("data:{};base64,{}", source.media_type, source.data),
            })),
            ContentBlock::ToolResult {
                tool_use_id,
                content,
                is_error,
            } => {
                flush_user(&mut parts, items);
                let text = match content {
                    ToolResultContent::Text(s) => s.clone(),
                    ToolResultContent::Json(v) => v.to_string(),
                };
                let output = if *is_error {
                    format!("Error: {text}")
                } else {
                    text
                };
                items.push(json!({
                    "type": "function_call_output",
                    "call_id": tool_use_id,
                    "output": output,
                }));
            }
            ContentBlock::Thinking { .. } | ContentBlock::ToolUse { .. } => {}
        }
    }
    flush_user(&mut parts, items);
}

fn flush_user(parts: &mut Vec<Value>, items: &mut Vec<Value>) {
    if !parts.is_empty() {
        items.push(json!({"role": "user", "content": std::mem::take(parts)}));
    }
}

fn assistant_items(blocks: &[ContentBlock], items: &mut Vec<Value>) {
    for block in blocks {
        match block {
            ContentBlock::Thinking { signature, .. } => {
                // Claude thinking blocks cannot be replayed to OpenAI.
                if let Some(replayed) = signature.as_deref().and_then(reasoning_items) {
                    items.extend(replayed);
                }
            }
            ContentBlock::Text { text } if !text.is_empty() => items.push(json!({
                "type": "message",
                "role": "assistant",
                "content": [{"type": "output_text", "text": text}],
            })),
            ContentBlock::ToolUse { id, name, input } => items.push(json!({
                "type": "function_call",
                "call_id": id,
                "name": name,
                "arguments": input.to_string(),
            })),
            _ => {}
        }
    }
}
