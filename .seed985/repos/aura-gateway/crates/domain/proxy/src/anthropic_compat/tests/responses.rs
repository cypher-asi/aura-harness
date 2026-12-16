//! Responses API request and response translation tests.

use super::*;

#[test]
fn optional_tool_arguments_survive_the_openai_responses_boundary() {
    let tools = json!([
        {"name": "run_command", "input_schema": {"type": "object", "properties": {
            "program": {"type": "string"}, "shell_script": {"type": "string"},
            "args": {"type": "array", "items": {"type": "string"}}
        }, "required": []}},
        {"name": "assign", "input_schema": {"type": "object", "properties": {
            "to": {"type": "string"}, "placement": {"type": "string", "enum": ["local", "cloud"]},
            "prompt": {"type": "string"}
        }, "required": ["prompt"]}},
        {"name": "queue_status", "input_schema": {"type": "object", "properties": {
            "since": {"type": "string"}
        }}}
    ]);
    let request = json!({"model": "gpt-test", "tools": tools,
        "messages": [{"role": "user", "content": "continue"}]});

    let upstream = anthropic_request_to_openai_responses(&request, "gpt-test").unwrap();

    for (sent, original) in upstream["tools"]
        .as_array()
        .unwrap()
        .iter()
        .zip(tools.as_array().unwrap())
    {
        assert_eq!(sent["strict"], false, "{sent}");
        assert_eq!(sent["parameters"], original["input_schema"]);
    }
    assert_eq!(request["tools"], tools);
}

#[test]
fn responses_request_replays_conversation_as_input_items() {
    let request = json!({
        "model": "aura-gpt-5-5",
        "system": [{"type": "text", "text": "Be helpful"}],
        "max_tokens": 2048,
        "reasoning_effort": "high",
        "tool_choice": {"type": "auto"},
        "tools": [{
            "name": "search_repo",
            "description": "Search repos",
            "input_schema": {"type": "object", "properties": {"query": {"type": "string"}}}
        }],
        "messages": [
            {"role": "user", "content": [{"type": "text", "text": "Find a repo"}]},
            {
                "role": "assistant",
                "content": [{
                    "type": "tool_use",
                    "id": "toolu_1",
                    "name": "search_repo",
                    "input": {"query": "aura"}
                }]
            },
            {
                "role": "user",
                "content": [{
                    "type": "tool_result",
                    "tool_use_id": "toolu_1",
                    "content": "found it"
                }]
            }
        ]
    });

    let upstream =
        anthropic_request_to_openai_responses(&request, "gpt-5.5").expect("responses translation");

    assert_eq!(upstream["model"], "gpt-5.5");
    assert_eq!(upstream["store"], Value::Bool(false));
    assert_eq!(upstream["instructions"], "Be helpful");
    assert_eq!(upstream["max_output_tokens"], 2048);
    assert_eq!(upstream["reasoning"]["effort"], "high");
    assert_eq!(upstream["tool_choice"], "auto");

    // Tools use the flat Responses function shape.
    assert_eq!(upstream["tools"][0]["type"], "function");
    assert_eq!(upstream["tools"][0]["name"], "search_repo");
    assert!(upstream["tools"][0]["parameters"].is_object());

    let input = upstream["input"].as_array().expect("input array");
    assert_eq!(input.len(), 3, "input items: {input:?}");

    // user text message
    assert_eq!(input[0]["role"], "user");
    assert_eq!(input[0]["content"][0]["type"], "input_text");
    assert_eq!(input[0]["content"][0]["text"], "Find a repo");

    // assistant function_call (arguments stringified)
    assert_eq!(input[1]["type"], "function_call");
    assert_eq!(input[1]["call_id"], "toolu_1");
    assert_eq!(input[1]["name"], "search_repo");
    assert_eq!(input[1]["arguments"], "{\"query\":\"aura\"}");

    // function_call_output referencing the same call_id
    assert_eq!(input[2]["type"], "function_call_output");
    assert_eq!(input[2]["call_id"], "toolu_1");
    assert_eq!(input[2]["output"], "found it");
}

#[test]
fn responses_request_omits_reasoning_without_effort() {
    let request = json!({
        "model": "aura-gpt-4.1",
        "max_tokens": 512,
        "tools": [{"name": "noop", "input_schema": {}}],
        "messages": [{"role": "user", "content": [{"type": "text", "text": "hi"}]}]
    });
    let upstream = anthropic_request_to_openai_responses(&request, "gpt-4.1").expect("translation");
    assert!(
        upstream.get("reasoning").is_none(),
        "non-reasoning model with tools must not receive a reasoning param: {upstream}"
    );
}

#[test]
fn xai_responses_request_maps_reasoning_and_remote_mcp_tools() {
    let request = json!({
        "model": "aura-grok-4-3",
        "max_tokens": 512,
        "reasoning_effort": "minimal",
        "xai_mcp_servers": [{
            "server_url": "https://mcp.deepwiki.com/mcp",
            "server_label": "deepwiki",
            "server_description": "Docs search",
            "allowed_tools": ["ask_question"]
        }],
        "xai_tools": [{
            "type": "web_search"
        }],
        "messages": [{"role": "user", "content": [{"type": "text", "text": "hi"}]}]
    });
    let upstream = anthropic_request_to_responses(Provider::Xai, &request, "grok-4.3")
        .expect("xai responses translation");

    assert_eq!(upstream["model"], "grok-4.3");
    assert_eq!(upstream["reasoning"]["effort"], "none");
    assert_eq!(upstream["tools"][0]["type"], "web_search");
    assert_eq!(upstream["tools"][1]["type"], "mcp");
    assert_eq!(
        upstream["tools"][1]["server_url"],
        "https://mcp.deepwiki.com/mcp"
    );
    assert_eq!(upstream["tools"][1]["allowed_tools"][0], "ask_question");
}

#[test]
fn xai_responses_request_preserves_grok_4_6_xhigh_reasoning() {
    let request = json!({
        "model": "aura-grok-4-6",
        "max_tokens": 512,
        "reasoning_effort": "xhigh",
        "xai_tools": [{"type": "web_search"}],
        "messages": [{"role": "user", "content": [{"type": "text", "text": "hi"}]}]
    });
    let upstream = anthropic_request_to_responses(Provider::Xai, &request, "grok-4.6")
        .expect("Grok 4.6 Responses translation");

    assert_eq!(upstream["model"], "grok-4.6");
    assert_eq!(upstream["reasoning"]["effort"], "xhigh");
}

#[test]
fn xai_responses_request_omits_reasoning_for_grok_build() {
    let request = json!({
        "model": "aura-grok-build-0-1",
        "max_tokens": 512,
        "reasoning_effort": "high",
        "xai_tools": [{
            "type": "web_search"
        }],
        "messages": [{"role": "user", "content": [{"type": "text", "text": "hi"}]}]
    });
    let upstream = anthropic_request_to_responses(Provider::Xai, &request, "grok-build-0.1")
        .expect("xai responses translation");

    assert_eq!(upstream["model"], "grok-build-0.1");
    assert!(
        upstream.get("reasoning").is_none(),
        "Grok Build must not receive unsupported reasoning: {upstream}"
    );
    assert_eq!(upstream["tools"][0]["type"], "web_search");
}

#[test]
fn responses_response_maps_text_and_tool_calls() {
    let response = json!({
        "id": "resp_123",
        "model": "gpt-5.5",
        "status": "completed",
        "output": [
            {"type": "reasoning", "id": "rs_1", "summary": []},
            {
                "type": "message",
                "id": "msg_1",
                "role": "assistant",
                "content": [{"type": "output_text", "text": "Here you go"}]
            },
            {
                "type": "function_call",
                "id": "fc_1",
                "call_id": "call_1",
                "name": "search_repo",
                "arguments": "{\"query\":\"aura\"}"
            }
        ],
        "usage": {
            "input_tokens": 42,
            "output_tokens": 7,
            "input_tokens_details": {
                "cached_tokens": 12,
                "cache_write_tokens": 5
            }
        }
    });

    let normalized = openai_responses_to_anthropic(&response, "aura-gpt-5-5").expect("normalize");

    assert_eq!(normalized["id"], "resp_123");
    assert_eq!(normalized["model"], "aura-gpt-5-5");
    assert_eq!(normalized["stop_reason"], "tool_use");
    assert_eq!(normalized["content"][0]["type"], "text");
    assert_eq!(normalized["content"][0]["text"], "Here you go");
    assert_eq!(normalized["content"][1]["type"], "tool_use");
    assert_eq!(normalized["content"][1]["id"], "call_1");
    assert_eq!(normalized["content"][1]["name"], "search_repo");
    assert_eq!(normalized["content"][1]["input"]["query"], "aura");
    assert_eq!(normalized["usage"]["input_tokens"], 42);
    assert_eq!(normalized["usage"]["output_tokens"], 7);
    assert_eq!(normalized["usage"]["cache_creation_input_tokens"], 5);
    assert_eq!(normalized["usage"]["cache_read_input_tokens"], 12);
}

#[test]
fn responses_response_maps_max_tokens_stop_reason() {
    let response = json!({
        "id": "resp_456",
        "status": "incomplete",
        "incomplete_details": {"reason": "max_output_tokens"},
        "output": [{
            "type": "message",
            "role": "assistant",
            "content": [{"type": "output_text", "text": "partial"}]
        }],
        "usage": {"input_tokens": 1, "output_tokens": 2}
    });
    let normalized = openai_responses_to_anthropic(&response, "gpt-5.5").expect("normalize");
    assert_eq!(normalized["stop_reason"], "max_tokens");
}
