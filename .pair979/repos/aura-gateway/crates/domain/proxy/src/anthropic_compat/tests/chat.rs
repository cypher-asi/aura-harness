//! Chat-completions translation, request validation and text extraction tests.

use super::*;

#[test]
fn translates_anthropic_request_to_openai_tools_format() {
    let request = json!({
        "model": "aura-gpt-4.1",
        "system": [{"type": "text", "text": "Be helpful"}],
        "messages": [
            {
                "role": "user",
                "content": [{"type": "text", "text": "Find a repo"}]
            },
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
                    "content": "done"
                }]
            }
        ],
        "tools": [{
            "name": "search_repo",
            "description": "Search repositories",
            "input_schema": {"type": "object"}
        }],
        "tool_choice": {"type": "tool", "name": "search_repo"},
        "max_tokens": 2048
    });

    let translated =
        request_to_upstream(Provider::OpenAi, "gpt-4.1", &request).expect("translation");

    assert_eq!(translated["model"], "gpt-4.1");
    assert_eq!(translated["messages"][0]["role"], "system");
    assert_eq!(translated["messages"][1]["role"], "user");
    assert_eq!(
        translated["messages"][2]["tool_calls"][0]["function"]["name"],
        "search_repo"
    );
    assert_eq!(translated["messages"][3]["role"], "tool");
    assert_eq!(translated["tool_choice"]["function"]["name"], "search_repo");
    assert_eq!(translated["max_completion_tokens"], 2048);
}

#[test]
fn translates_mixed_tool_results_before_follow_up_user_content() {
    let request = json!({
        "model": "aura-gpt-4.1",
        "messages": [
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
                "content": [
                    {"type": "text", "text": "Here is the screenshot."},
                    {
                        "type": "image",
                        "source": {
                            "media_type": "image/png",
                            "data": "ZmFrZQ=="
                        }
                    },
                    {
                        "type": "tool_result",
                        "tool_use_id": "toolu_1",
                        "content": [{"type": "text", "text": "repo found"}]
                    },
                    {"type": "text", "text": "Please summarize it."}
                ]
            }
        ]
    });

    let translated =
        request_to_upstream(Provider::OpenAi, "gpt-4.1", &request).expect("translation");
    let messages = translated["messages"].as_array().expect("messages array");

    assert_eq!(messages[0]["role"], "assistant");
    assert_eq!(messages[1]["role"], "tool");
    assert_eq!(messages[1]["tool_call_id"], "toolu_1");
    assert_eq!(messages[1]["content"], "repo found");
    assert_eq!(messages[2]["role"], "user");
    assert_eq!(messages[2]["content"][0]["type"], "text");
    assert_eq!(messages[2]["content"][0]["text"], "Here is the screenshot.");
    assert_eq!(messages[2]["content"][1]["type"], "image_url");
    assert_eq!(messages[2]["content"][2]["type"], "text");
    assert_eq!(messages[2]["content"][2]["text"], "Please summarize it.");
}

#[test]
fn translates_openai_response_to_anthropic_blocks() {
    let response = json!({
        "id": "chatcmpl_123",
        "model": "gpt-4.1",
        "choices": [{
            "finish_reason": "tool_calls",
            "message": {
                "role": "assistant",
                "content": "Let me check that.",
                "tool_calls": [{
                    "id": "call_1",
                    "type": "function",
                    "function": {
                        "name": "search_repo",
                        "arguments": "{\"query\":\"aura\"}"
                    }
                }]
            }
        }],
        "usage": {
            "prompt_tokens": 12,
            "completion_tokens": 7,
            "prompt_tokens_details": {
                "cached_tokens": 8,
                "cache_write_tokens": 3
            }
        }
    });

    let translated =
        response_from_upstream(Provider::OpenAi, "aura-gpt-4.1", &response).expect("translation");

    assert_eq!(translated["model"], "aura-gpt-4.1");
    assert_eq!(translated["stop_reason"], "tool_use");
    assert_eq!(translated["content"][0]["type"], "text");
    assert_eq!(translated["content"][1]["type"], "tool_use");
    assert_eq!(translated["usage"]["input_tokens"], 12);
    assert_eq!(translated["usage"]["output_tokens"], 7);
    assert_eq!(translated["usage"]["cache_creation_input_tokens"], 3);
    assert_eq!(translated["usage"]["cache_read_input_tokens"], 8);
}

#[test]
fn translates_moonshot_top_level_cached_tokens() {
    let response = json!({
        "id": "chatcmpl_kimi",
        "model": "kimi-k3",
        "choices": [{
            "finish_reason": "stop",
            "message": {
                "role": "assistant",
                "reasoning_content": "I can answer directly.",
                "content": "Done"
            }
        }],
        "usage": {
            "prompt_tokens": 100,
            "completion_tokens": 20,
            "cached_tokens": 40
        }
    });

    for provider in [Provider::Moonshot, Provider::Fireworks] {
        let translated =
            response_from_upstream(provider, "aura-kimi-k3", &response).expect("translation");
        assert_eq!(translated["model"], "aura-kimi-k3");
        assert_eq!(translated["usage"]["input_tokens"], 100);
        assert_eq!(translated["usage"]["output_tokens"], 20);
        assert_eq!(translated["usage"]["cache_read_input_tokens"], 40);
        assert_eq!(translated["content"][0]["type"], "thinking");
        assert_eq!(
            translated["content"][0]["thinking"],
            "I can answer directly."
        );
        assert_eq!(translated["content"][1]["type"], "text");
    }
}

#[test]
fn translates_deepseek_cache_usage_aliases() {
    let response = json!({
        "id": "deepseek_123",
        "model": "deepseek-v4-flash",
        "choices": [{
            "finish_reason": "stop",
            "message": {
                "role": "assistant",
                "content": "Done"
            }
        }],
        "usage": {
            "prompt_tokens": 100,
            "completion_tokens": 20,
            "prompt_cache_miss_tokens": 30,
            "prompt_cache_hit_tokens": 70
        }
    });

    let translated =
        response_from_upstream(Provider::DeepSeek, "aura-deepseek-v4-flash", &response)
            .expect("translation");

    assert_eq!(translated["model"], "aura-deepseek-v4-flash");
    assert_eq!(translated["usage"]["input_tokens"], 100);
    assert_eq!(translated["usage"]["output_tokens"], 20);
    assert_eq!(translated["usage"]["cache_creation_input_tokens"], 30);
    assert_eq!(translated["usage"]["cache_read_input_tokens"], 70);
}

#[test]
fn rejects_openai_requests_with_anthropic_thinking() {
    let request = json!({
        "model": "aura-gpt-4.1",
        "system": [{"type": "text", "text": "Be helpful"}],
        "messages": [{
            "role": "user",
            "content": [{"type": "text", "text": "Hello"}]
        }],
        "thinking": {"type": "enabled", "budget_tokens": 2048}
    });

    let error = validate_request(Provider::OpenAi, &request).expect_err("request should fail");
    assert!(error.contains("do not support Anthropic thinking"));
}

#[test]
fn rejects_openai_requests_with_unsupported_message_blocks() {
    let request = json!({
        "model": "aura-gpt-4.1",
        "messages": [{
            "role": "assistant",
            "content": [{"type": "thinking", "thinking": "secret"}]
        }]
    });

    let error = validate_request(Provider::OpenAi, &request).expect_err("request should fail");
    assert!(error.contains("do not support `thinking` blocks"));
}

#[test]
fn rejects_fireworks_requests_with_store_flag() {
    let request = json!({
        "model": "aura-kimi-k2-6",
        "store": true,
        "messages": [{
            "role": "user",
            "content": "Hello"
        }]
    });

    let error = validate_request(Provider::Fireworks, &request).expect_err("request should fail");
    assert!(error.contains("do not allow request-level persistence controls"));
}

#[test]
fn rejects_fireworks_requests_with_response_state_replay() {
    let request = json!({
        "model": "aura-kimi-k2-6",
        "response_id": "resp_123",
        "messages": [{
            "role": "user",
            "content": "Hello"
        }]
    });

    let error = validate_request(Provider::Fireworks, &request).expect_err("request should fail");
    assert!(error.contains("stateless inference for privacy"));
}

#[test]
fn translates_string_shorthand_messages_for_openai_requests() {
    let request = json!({
        "model": "aura-gpt-4.1",
        "messages": [
            {
                "role": "user",
                "content": "Hello from shorthand"
            },
            {
                "role": "assistant",
                "content": "Partial answer"
            }
        ]
    });

    let translated =
        request_to_upstream(Provider::OpenAi, "gpt-4.1", &request).expect("translation");

    assert_eq!(translated["messages"][0]["role"], "user");
    assert_eq!(translated["messages"][0]["content"], "Hello from shorthand");
    assert_eq!(translated["messages"][1]["role"], "assistant");
    assert_eq!(translated["messages"][1]["content"], "Partial answer");
}

#[test]
fn forwards_streaming_and_high_value_compat_fields_for_openai_requests() {
    let request = json!({
        "model": "aura-gpt-4.1",
        "stream": true,
        "top_p": 0.9,
        "stop_sequences": ["DONE", "STOP"],
        "messages": [
            {
                "role": "user",
                "content": "Hello"
            }
        ]
    });

    let translated =
        request_to_upstream(Provider::OpenAi, "gpt-4.1", &request).expect("translation");

    assert_eq!(translated["stream"], Value::Bool(true));
    assert_eq!(
        translated["stream_options"]["include_usage"],
        Value::Bool(true)
    );
    assert_eq!(translated["top_p"], json!(0.9));
    assert_eq!(translated["stop"], json!(["DONE", "STOP"]));
}

#[test]
fn extracts_last_user_text_from_string_and_block_content() {
    let request = json!({
        "messages": [
            {
                "role": "user",
                "content": "Earlier"
            },
            {
                "role": "assistant",
                "content": [{"type": "text", "text": "Reply"}]
            },
            {
                "role": "user",
                "content": [
                    {"type": "text", "text": "Latest"},
                    {"type": "image", "source": {"type": "base64", "media_type": "image/png", "data": "abc"}},
                    {"type": "text", "text": "Question"}
                ]
            }
        ]
    });

    assert_eq!(extract_last_user_text(&request), "Latest\n\nQuestion");
}

#[test]
fn extracts_response_text_from_text_blocks() {
    let response = json!({
        "content": [
            {"type": "text", "text": "First"},
            {"type": "tool_use", "id": "toolu_1", "name": "search", "input": {"q": "aura"}},
            {"type": "text", "text": "Second"}
        ]
    });

    assert_eq!(extract_response_text(&response), "First\n\nSecond");
}
