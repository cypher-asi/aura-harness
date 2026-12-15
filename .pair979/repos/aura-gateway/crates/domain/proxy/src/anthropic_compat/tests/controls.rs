//! Reasoning effort, sampling and prompt-cache control translation tests.

use super::*;

#[test]
fn translates_reasoning_effort_to_openai_native() {
    let request = json!({
        "model": "aura-gpt-5-5",
        "messages": [{"role": "user", "content": [{"type": "text", "text": "hi"}]}],
        "max_tokens": 1024,
        "reasoning_effort": "minimal"
    });
    let upstream = request_to_upstream(Provider::OpenAi, "gpt-5.5", &request).expect("translation");
    assert_eq!(
        upstream["reasoning_effort"],
        Value::String("none".to_string())
    );

    // Aura's neutral `max` maps to OpenAI's native `xhigh`.
    let request = json!({
        "model": "aura-gpt-5-5",
        "messages": [{"role": "user", "content": [{"type": "text", "text": "hi"}]}],
        "max_tokens": 1024,
        "reasoning_effort": "max"
    });
    let upstream = request_to_upstream(Provider::OpenAi, "gpt-5.5", &request).expect("translation");
    assert_eq!(
        upstream["reasoning_effort"],
        Value::String("xhigh".to_string())
    );
}

#[test]
fn forwards_supported_openai_prompt_cache_controls() {
    let request = json!({
        "model": "aura-gpt-5-5",
        "messages": [{"role": "user", "content": "hi"}],
        "prompt_cache_key": "instance:abc-123",
        "prompt_cache_retention": "24h"
    });
    let chat = request_to_upstream(Provider::OpenAi, "gpt-5.5", &request).expect("translation");
    assert_eq!(chat["prompt_cache_key"], "instance:abc-123");
    assert_eq!(chat["prompt_cache_retention"], "24h");

    let responses =
        anthropic_request_to_openai_responses(&request, "gpt-5.5").expect("responses translation");
    assert_eq!(responses["prompt_cache_key"], "instance:abc-123");
    assert_eq!(responses["prompt_cache_retention"], "24h");
}

#[test]
fn translates_gpt_5_6_effort_and_cache_controls() {
    let request = json!({
        "model": "aura-gpt-5-6-sol",
        "messages": [{"role": "user", "content": "hi"}],
        "reasoning_effort": "max",
        "prompt_cache_key": "instance:abc-123",
        "prompt_cache_retention": "24h"
    });
    let chat = request_to_upstream(Provider::OpenAi, "gpt-5.6-sol", &request).expect("translation");
    assert_eq!(chat["reasoning_effort"], "max");
    assert_eq!(chat["prompt_cache_key"], "instance:abc-123");
    assert_eq!(chat["prompt_cache_options"]["ttl"], "30m");
    assert!(chat.get("prompt_cache_retention").is_none());

    let mut xhigh = request.clone();
    xhigh["reasoning_effort"] = json!("xhigh");
    let responses = anthropic_request_to_openai_responses(&xhigh, "gpt-5.6-sol")
        .expect("responses translation");
    assert_eq!(responses["reasoning"]["effort"], "xhigh");
    assert_eq!(responses["prompt_cache_options"]["ttl"], "30m");
}

#[test]
fn translates_gpt_6_effort_cache_and_sampling_controls() {
    let request = json!({
        "model": "aura-gpt-6-astra",
        "messages": [{"role": "user", "content": "hi"}],
        "reasoning_effort": "minimal",
        "prompt_cache_key": "instance:abc-123",
        "temperature": 0.7,
        "top_p": 0.9
    });
    let astra =
        request_to_upstream(Provider::OpenAi, "gpt-6-astra", &request).expect("translation");
    assert_eq!(astra["reasoning_effort"], "low");
    assert_eq!(astra["prompt_cache_options"]["ttl"], "30m");
    assert!(astra.get("temperature").is_none());
    assert!(astra.get("top_p").is_none());

    let mut sol_request = request.clone();
    sol_request["model"] = json!("aura-gpt-6-sol");
    sol_request["reasoning_effort"] = json!("minimal");
    let sol =
        request_to_upstream(Provider::OpenAi, "gpt-6-sol", &sol_request).expect("translation");
    assert_eq!(sol["reasoning_effort"], "none");
    assert_eq!(sol["temperature"], 0.7);
    assert_eq!(sol["top_p"], 0.9);
}

#[test]
fn drops_unsupported_extended_retention_for_gpt_5_4_mini() {
    let request = json!({
        "model": "aura-gpt-5-4-mini",
        "messages": [{"role": "user", "content": "hi"}],
        "prompt_cache_key": "instance:abc-123",
        "prompt_cache_retention": "24h"
    });
    let upstream =
        request_to_upstream(Provider::OpenAi, "gpt-5.4-mini", &request).expect("translation");
    assert_eq!(upstream["prompt_cache_key"], "instance:abc-123");
    assert!(upstream.get("prompt_cache_retention").is_none());
}

#[test]
fn translates_reasoning_effort_to_xai_native() {
    for model in ["grok-4.7", "grok-4.6"] {
        for (tier, expected) in [
            ("low", "low"),
            ("medium", "medium"),
            ("high", "high"),
            ("xhigh", "xhigh"),
            ("max", "xhigh"),
        ] {
            let request = json!({
                "model": model,
                "messages": [{"role": "user", "content": [{"type": "text", "text": "hi"}]}],
                "max_tokens": 1024,
                "reasoning_effort": tier
            });
            let upstream = request_to_upstream(Provider::Xai, model, &request)
                .expect("current Grok translation");
            assert_eq!(upstream["reasoning_effort"], expected);
        }
    }

    let request = json!({
        "model": "aura-grok-4-5",
        "messages": [{"role": "user", "content": [{"type": "text", "text": "hi"}]}],
        "max_tokens": 1024,
        "reasoning_effort": "high"
    });
    let upstream = request_to_upstream(Provider::Xai, "grok-4.5", &request).expect("translation");
    assert_eq!(
        upstream["reasoning_effort"],
        Value::String("high".to_string())
    );

    let request = json!({
        "model": "aura-grok-4-3",
        "messages": [{"role": "user", "content": [{"type": "text", "text": "hi"}]}],
        "max_tokens": 1024,
        "reasoning_effort": "minimal"
    });
    let upstream = request_to_upstream(Provider::Xai, "grok-4.3", &request).expect("translation");
    assert_eq!(
        upstream["reasoning_effort"],
        Value::String("none".to_string())
    );

    let request = json!({
        "model": "aura-grok-4-3",
        "messages": [{"role": "user", "content": [{"type": "text", "text": "hi"}]}],
        "max_tokens": 1024,
        "reasoning_effort": "max"
    });
    let upstream = request_to_upstream(Provider::Xai, "grok-4.3", &request).expect("translation");
    assert_eq!(
        upstream["reasoning_effort"],
        Value::String("high".to_string())
    );
}

#[test]
fn drops_reasoning_effort_for_xai_grok_build_chat_completions() {
    let request = json!({
        "model": "aura-grok-build-0-1",
        "messages": [{"role": "user", "content": [{"type": "text", "text": "hi"}]}],
        "max_tokens": 1024,
        "reasoning_effort": "high"
    });
    let upstream =
        request_to_upstream(Provider::Xai, "grok-build-0.1", &request).expect("translation");
    assert_eq!(upstream["model"], "grok-build-0.1");
    assert!(
        upstream.get("reasoning_effort").is_none(),
        "Grok Build must not receive unsupported reasoning_effort: {upstream}"
    );
}

#[test]
fn folds_minimal_to_low_for_fireworks_open_weight() {
    let request = json!({
        "model": "aura-oss-120b",
        "messages": [{"role": "user", "content": [{"type": "text", "text": "hi"}]}],
        "max_tokens": 1024,
        "reasoning_effort": "minimal"
    });
    let upstream =
        request_to_upstream(Provider::Fireworks, "gpt-oss-120b", &request).expect("translation");
    assert_eq!(
        upstream["reasoning_effort"],
        Value::String("low".to_string())
    );
}

#[test]
fn maps_kimi_k3_reasoning_effort_and_prompt_cache_key() {
    for (tier, expected) in [
        ("low", "low"),
        ("medium", "high"),
        ("high", "high"),
        ("xhigh", "high"),
        ("max", "max"),
    ] {
        let request = json!({
            "model": "aura-kimi-k3",
            "messages": [{"role": "user", "content": [{"type": "text", "text": "hi"}]}],
            "max_tokens": 1024,
            "reasoning_effort": tier,
            "prompt_cache_key": "workspace-123",
            "temperature": 0,
            "top_p": 1
        });
        let upstream =
            request_to_upstream(Provider::Moonshot, "kimi-k3", &request).expect("translation");
        assert_eq!(upstream["reasoning_effort"], expected);
        assert_eq!(upstream["prompt_cache_key"], "workspace-123");
        assert!(upstream.get("temperature").is_none());
        assert!(upstream.get("top_p").is_none());
        assert!(upstream.get("prompt_cache_options").is_none());
        assert!(upstream.get("prompt_cache_retention").is_none());
    }
}

#[test]
fn maps_managed_kimi_k3_reasoning_effort_for_fireworks() {
    for (tier, expected) in [
        ("low", "low"),
        ("medium", "medium"),
        ("high", "high"),
        ("xhigh", "high"),
        ("max", "max"),
    ] {
        let request = json!({
            "model": "aura-kimi-k3",
            "messages": [{"role": "user", "content": [{"type": "text", "text": "hi"}]}],
            "max_tokens": 1024,
            "reasoning_effort": tier,
            "temperature": 0,
            "top_p": 0.9
        });
        let upstream = request_to_upstream(
            Provider::Fireworks,
            "accounts/fireworks/models/kimi-k3",
            &request,
        )
        .expect("translation");
        assert_eq!(upstream["reasoning_effort"], expected);
        assert_eq!(upstream["temperature"], json!(0.0));
        assert_eq!(upstream["top_p"], json!(0.9));
    }
}

#[test]
fn preserves_kimi_k3_reasoning_content_for_tool_turn_replay() {
    let request = json!({
        "model": "aura-kimi-k3",
        "messages": [
            {
                "role": "user",
                "content": [{"type": "text", "text": "Check the weather."}]
            },
            {
                "role": "assistant",
                "content": [
                    {
                        "type": "thinking",
                        "thinking": "I should call the weather tool.",
                        "signature": "moonshot"
                    },
                    {
                        "type": "tool_use",
                        "id": "call_weather",
                        "name": "get_weather",
                        "input": {"city": "Karachi"}
                    }
                ]
            },
            {
                "role": "user",
                "content": [{
                    "type": "tool_result",
                    "tool_use_id": "call_weather",
                    "content": "Sunny"
                }]
            }
        ],
        "max_tokens": 1024
    });

    let upstream =
        request_to_upstream(Provider::Moonshot, "kimi-k3", &request).expect("translation");
    let assistant = upstream["messages"]
        .as_array()
        .and_then(|messages| {
            messages
                .iter()
                .find(|message| message["role"] == "assistant")
        })
        .expect("assistant message");
    assert_eq!(
        assistant["reasoning_content"],
        "I should call the weather tool."
    );
    assert_eq!(assistant["tool_calls"][0]["id"], "call_weather");
}

#[test]
fn strips_provider_neutral_controls_for_anthropic_upstream() {
    let request = json!({
        "model": "aura-claude-opus-5",
        "messages": [{"role": "user", "content": [{"type": "text", "text": "hi"}]}],
        "max_tokens": 1024,
        "output_config": {"effort": "high"},
        "thinking": {"type": "adaptive"},
        "reasoning_effort": "max",
        "prompt_cache_key": "agent:abc-123",
        "prompt_cache_retention": "24h"
    });
    let upstream =
        request_to_upstream(Provider::Anthropic, "claude-opus-5", &request).expect("translation");
    for key in [
        "reasoning_effort",
        "prompt_cache_key",
        "prompt_cache_retention",
    ] {
        assert!(
            upstream.get(key).is_none(),
            "Anthropic must not receive neutral key {key}: {upstream}"
        );
    }
    // Anthropic-native reasoning controls are left untouched.
    assert_eq!(
        upstream["output_config"]["effort"],
        Value::String("high".to_string())
    );
    assert_eq!(upstream["thinking"]["type"], "adaptive");
}

#[test]
fn drops_reasoning_effort_for_deepseek() {
    let request = json!({
        "model": "aura-deepseek-v4-pro",
        "messages": [{"role": "user", "content": [{"type": "text", "text": "hi"}]}],
        "max_tokens": 1024,
        "reasoning_effort": "high"
    });
    let upstream =
        request_to_upstream(Provider::DeepSeek, "deepseek-chat", &request).expect("translation");
    assert!(
        upstream.get("reasoning_effort").is_none(),
        "DeepSeek has no effort knob: {upstream}"
    );
}
