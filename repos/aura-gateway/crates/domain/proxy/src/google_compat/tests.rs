use super::*;

#[test]
fn translates_system_messages_and_generation_config() {
    let request = json!({
        "model": "aura-gemini-2-5-pro",
        "system": [{"type": "text", "text": "Be helpful"}],
        "max_tokens": 1024,
        "temperature": 0.5,
        "reasoning_effort": "high",
        "messages": [
            {"role": "user", "content": [{"type": "text", "text": "Hello"}]},
            {"role": "assistant", "content": [{"type": "text", "text": "Hi there"}]}
        ]
    });

    let body = request_to_gemini("gemini-2.5-pro", &request).expect("translation");

    assert_eq!(body["systemInstruction"]["parts"][0]["text"], "Be helpful");
    assert_eq!(body["contents"][0]["role"], "user");
    assert_eq!(body["contents"][0]["parts"][0]["text"], "Hello");
    assert_eq!(body["contents"][1]["role"], "model");
    assert_eq!(body["contents"][1]["parts"][0]["text"], "Hi there");
    assert_eq!(body["generationConfig"]["maxOutputTokens"], 1024);
    assert_eq!(body["generationConfig"]["temperature"], 0.5);
    assert_eq!(
        body["generationConfig"]["thinkingConfig"]["thinkingBudget"],
        16_384
    );
    // Streaming is encoded in the URL, never the body.
    assert!(body.get("stream").is_none());
}

#[test]
fn translates_tools_and_tool_results_with_resolved_names() {
    let request = json!({
        "model": "aura-gemini-2-5-flash",
        "tools": [{
            "name": "search_repo",
            "description": "Search repos",
            "input_schema": {
                "type": "object",
                "$schema": "http://json-schema.org/draft-07/schema#",
                "additionalProperties": false,
                "properties": {"query": {"type": "string"}}
            }
        }],
        "tool_choice": {"type": "auto"},
        "messages": [
            {"role": "user", "content": [{"type": "text", "text": "find aura"}]},
            {"role": "assistant", "content": [{
                "type": "tool_use", "id": "toolu_1", "name": "search_repo",
                "input": {"query": "aura"}
            }]},
            {"role": "user", "content": [{
                "type": "tool_result", "tool_use_id": "toolu_1", "content": "found it"
            }]}
        ]
    });

    let body = request_to_gemini("gemini-2.5-flash", &request).expect("translation");

    // Tool declaration uses Gemini's functionDeclarations shape and the
    // schema is stripped of unsupported keywords.
    let decl = &body["tools"][0]["functionDeclarations"][0];
    assert_eq!(decl["name"], "search_repo");
    assert!(decl["parameters"].get("$schema").is_none());
    assert!(decl["parameters"].get("additionalProperties").is_none());
    assert_eq!(decl["parameters"]["properties"]["query"]["type"], "string");

    assert_eq!(body["toolConfig"]["functionCallingConfig"]["mode"], "AUTO");

    // Assistant tool_use -> functionCall; tool_result -> functionResponse
    // with the name resolved from the prior tool_use.
    assert_eq!(
        body["contents"][1]["parts"][0]["functionCall"]["name"],
        "search_repo"
    );
    let fr = &body["contents"][2]["parts"][0]["functionResponse"];
    assert_eq!(fr["name"], "search_repo");
    assert_eq!(fr["response"]["result"], "found it");
}

#[test]
fn normalizes_numeric_tool_schema_enums_for_gemini() {
    let request = json!({
        "model": "aura-gemini-3-5-flash",
        "tools": [{
            "name": "render_preview",
            "description": "Render a preview at the requested scale",
            "input_schema": {
                "type": "object",
                "properties": {
                    "scale": {
                        "type": "integer",
                        "enum": [4, 6, 8]
                    },
                    "enabled": {
                        "type": "boolean",
                        "enum": [true, false]
                    }
                }
            }
        }],
        "messages": [{"role": "user", "content": "Render it"}]
    });

    let body = request_to_gemini("gemini-3.5-flash", &request).expect("translation");
    let properties = &body["tools"][0]["functionDeclarations"][0]["parameters"]["properties"];

    assert_eq!(properties["scale"]["type"], "integer");
    assert_eq!(properties["scale"]["enum"], json!(["4", "6", "8"]));
    assert_eq!(properties["enabled"]["type"], "boolean");
    assert_eq!(properties["enabled"]["enum"], json!(["true", "false"]));
}

#[test]
fn maps_gemini_response_text_and_function_calls() {
    let response = json!({
        "candidates": [{
            "content": {
                "role": "model",
                "parts": [
                    {"text": "Let me search"},
                    {"functionCall": {"name": "search_repo", "args": {"query": "aura"}}}
                ]
            },
            "finishReason": "STOP"
        }],
        "usageMetadata": {
            "promptTokenCount": 42,
            "candidatesTokenCount": 7,
            "thoughtsTokenCount": 5,
            "cachedContentTokenCount": 10
        }
    });

    let normalized = response_from_gemini("aura-gemini-2-5-pro", &response).expect("normalize");

    assert_eq!(normalized["model"], "aura-gemini-2-5-pro");
    assert_eq!(normalized["stop_reason"], "tool_use");
    assert_eq!(normalized["content"][0]["type"], "text");
    assert_eq!(normalized["content"][0]["text"], "Let me search");
    assert_eq!(normalized["content"][1]["type"], "tool_use");
    assert_eq!(normalized["content"][1]["name"], "search_repo");
    assert_eq!(normalized["content"][1]["input"]["query"], "aura");
    assert_eq!(normalized["usage"]["input_tokens"], 42);
    // candidates + thoughts tokens fold into output.
    assert_eq!(normalized["usage"]["output_tokens"], 12);
    assert_eq!(normalized["usage"]["cache_read_input_tokens"], 10);
}

#[test]
fn maps_max_tokens_finish_reason() {
    let response = json!({
        "candidates": [{
            "content": {"role": "model", "parts": [{"text": "partial"}]},
            "finishReason": "MAX_TOKENS"
        }],
        "usageMetadata": {"promptTokenCount": 1, "candidatesTokenCount": 2}
    });
    let normalized = response_from_gemini("gemini-2.5-flash", &response).expect("normalize");
    assert_eq!(normalized["stop_reason"], "max_tokens");
    assert_eq!(normalized["usage"]["output_tokens"], 2);
}
