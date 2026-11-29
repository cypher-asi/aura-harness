//! OpenAI-compatible chat-completions stream translation (OpenAI, Moonshot, Fireworks, DeepSeek).

use super::*;

#[tokio::test]
async fn openai_text_stream_translates_to_anthropic_events() {
    let stream = bytes_stream(vec![
        "data: {\"id\":\"chatcmpl-123\",\"model\":\"gpt-4.1\",\"choices\":[{\"index\":0,\"delta\":{\"role\":\"assistant\",\"content\":\"Hello\"},\"finish_reason\":null}],\"usage\":null}\n\n",
        "data: {\"id\":\"chatcmpl-123\",\"model\":\"gpt-4.1\",\"choices\":[{\"index\":0,\"delta\":{\"content\":\" world\"},\"finish_reason\":\"stop\"}],\"usage\":null}\n\n",
        "data: {\"id\":\"chatcmpl-123\",\"model\":\"gpt-5.6-sol\",\"choices\":[],\"usage\":{\"prompt_tokens\":11,\"completion_tokens\":5,\"prompt_tokens_details\":{\"cached_tokens\":4,\"cache_write_tokens\":3}}}\n\n",
        "data: [DONE]\n\n",
    ]);
    let (tx, rx) = oneshot::channel();
    let mut tee = TeeStream {
        inner: Box::pin(stream),
        adapter: StreamAdapter::new(Provider::OpenAi, OpenAiApi::ChatCompletions, "aura-gpt-4.1"),
        usage_tx: Some(tx),
        finished: false,
        pending_output: VecDeque::new(),
        provider_request_id: "req_openai_text".to_string(),
    };

    let mut emitted = Vec::new();
    while let Some(chunk) = tee.next().await {
        emitted.push(String::from_utf8_lossy(&chunk.unwrap()).to_string());
    }

    let usage = rx.await.unwrap();
    assert_eq!(usage.input_tokens, 11);
    assert_eq!(usage.output_tokens, 5);
    assert_eq!(usage.cache_creation_input_tokens, 3);
    assert_eq!(usage.cache_read_input_tokens, 4);
    assert!(emitted
        .iter()
        .any(|chunk| chunk.contains("event: message_start")));
    assert!(emitted
        .iter()
        .any(|chunk| chunk.contains("\"text\":\"Hello\"")));
    assert!(emitted
        .iter()
        .any(|chunk| chunk.contains("\"text\":\" world\"")));
    assert!(emitted
        .iter()
        .any(|chunk| chunk.contains("\"stop_reason\":\"end_turn\"")));
    assert!(emitted
        .iter()
        .any(|chunk| chunk.contains("event: message_stop")));
}

#[tokio::test]
async fn moonshot_stream_captures_top_level_cached_tokens() {
    let stream = bytes_stream(vec![
        "data: {\"id\":\"chatcmpl-kimi\",\"model\":\"kimi-k3\",\"choices\":[{\"index\":0,\"delta\":{\"role\":\"assistant\",\"reasoning_content\":\"Think first.\"},\"finish_reason\":null}],\"usage\":null}\n\n",
        "data: {\"id\":\"chatcmpl-kimi\",\"model\":\"kimi-k3\",\"choices\":[{\"index\":0,\"delta\":{\"content\":\"Hello\"},\"finish_reason\":\"stop\"}],\"usage\":null}\n\n",
        "data: {\"id\":\"chatcmpl-kimi\",\"model\":\"kimi-k3\",\"choices\":[],\"usage\":{\"prompt_tokens\":100,\"completion_tokens\":20,\"cached_tokens\":40}}\n\n",
        "data: [DONE]\n\n",
    ]);
    let (tx, rx) = oneshot::channel();
    let mut tee = TeeStream {
        inner: Box::pin(stream),
        adapter: StreamAdapter::new(
            Provider::Moonshot,
            OpenAiApi::ChatCompletions,
            "aura-kimi-k3",
        ),
        usage_tx: Some(tx),
        finished: false,
        pending_output: VecDeque::new(),
        provider_request_id: "req_moonshot".to_string(),
    };

    let mut emitted = Vec::new();
    while let Some(chunk) = tee.next().await {
        emitted.push(String::from_utf8_lossy(&chunk.unwrap()).to_string());
    }
    let joined = emitted.join("");

    let usage = rx.await.unwrap();
    assert_eq!(usage.model.as_deref(), Some("kimi-k3"));
    assert_eq!(usage.input_tokens, 100);
    assert_eq!(usage.output_tokens, 20);
    assert_eq!(usage.cache_read_input_tokens, 40);
    assert!(joined.contains("\"type\":\"thinking\""));
    assert!(joined.contains("\"type\":\"thinking_delta\""));
    assert!(joined.contains("\"thinking\":\"Think first.\""));
    assert!(joined.contains("\"index\":1"));
    assert!(joined.contains("\"type\":\"text\""));
}

#[tokio::test]
async fn fireworks_kimi_stream_preserves_reasoning_and_cached_tokens() {
    let stream = bytes_stream(vec![
        "data: {\"id\":\"chatcmpl-kimi\",\"model\":\"accounts/fireworks/models/kimi-k3\",\"choices\":[{\"index\":0,\"delta\":{\"role\":\"assistant\",\"reasoning_content\":\"Think first.\"},\"finish_reason\":null}],\"usage\":null}\n\n",
        "data: {\"id\":\"chatcmpl-kimi\",\"model\":\"accounts/fireworks/models/kimi-k3\",\"choices\":[{\"index\":0,\"delta\":{\"content\":\"Hello\"},\"finish_reason\":\"stop\"}],\"usage\":null}\n\n",
        "data: {\"id\":\"chatcmpl-kimi\",\"model\":\"accounts/fireworks/models/kimi-k3\",\"choices\":[],\"usage\":{\"prompt_tokens\":100,\"completion_tokens\":20,\"prompt_tokens_details\":{\"cached_tokens\":40}}}\n\n",
        "data: [DONE]\n\n",
    ]);
    let (tx, rx) = oneshot::channel();
    let mut tee = TeeStream {
        inner: Box::pin(stream),
        adapter: StreamAdapter::new(
            Provider::Fireworks,
            OpenAiApi::ChatCompletions,
            "aura-kimi-k3",
        ),
        usage_tx: Some(tx),
        finished: false,
        pending_output: VecDeque::new(),
        provider_request_id: "req_fireworks_kimi".to_string(),
    };

    let mut emitted = Vec::new();
    while let Some(chunk) = tee.next().await {
        emitted.push(String::from_utf8_lossy(&chunk.unwrap()).to_string());
    }
    let joined = emitted.join("");
    let usage = rx.await.unwrap();

    assert_eq!(usage.input_tokens, 100);
    assert_eq!(usage.output_tokens, 20);
    assert_eq!(usage.cache_read_input_tokens, 40);
    assert!(joined.contains("\"type\":\"thinking_delta\""));
    assert!(joined.contains("\"thinking\":\"Think first.\""));
    assert!(joined.contains("\"type\":\"text\""));

    // Replay the actual thinking block emitted by the streaming adapter,
    // not a hand-written signature, through the managed route's next call.
    let events: Vec<Value> = joined
        .lines()
        .filter_map(|line| line.strip_prefix("data: "))
        .filter_map(|data| serde_json::from_str(data).ok())
        .collect();
    let mut thinking = events
        .iter()
        .find_map(|event| {
            let block = event.get("content_block")?;
            (block["type"] == "thinking").then(|| block.clone())
        })
        .expect("stream thinking block");
    let reasoning: String = events
        .iter()
        .filter_map(|event| event.pointer("/delta/thinking").and_then(Value::as_str))
        .collect();
    thinking["thinking"] = Value::String(reasoning.clone());
    let followup = json!({
        "model": "aura-kimi-k3",
        "max_tokens": 1024,
        "messages": [
            {"role": "user", "content": "Hi"},
            {"role": "assistant", "content": [thinking, {"type": "text", "text": "Hello"}]},
            {"role": "user", "content": "Continue"}
        ]
    });
    crate::anthropic_compat::validate_request(Provider::Fireworks, &followup)
        .expect("accept reasoning emitted by the Kimi stream");
    let upstream = crate::anthropic_compat::request_to_upstream(
        Provider::Fireworks,
        "accounts/fireworks/models/kimi-k3",
        &followup,
    )
    .expect("translate streaming history");
    assert_eq!(upstream["messages"][1]["reasoning_content"], reasoning);
    assert_eq!(upstream["messages"][1]["content"], "Hello");
}

#[tokio::test]
async fn openai_tool_call_stream_translates_to_tool_use_blocks() {
    let stream = bytes_stream(vec![
        "data: {\"id\":\"chatcmpl-456\",\"model\":\"gpt-4.1\",\"choices\":[{\"index\":0,\"delta\":{\"role\":\"assistant\",\"tool_calls\":[{\"index\":0,\"id\":\"call_1\",\"type\":\"function\",\"function\":{\"name\":\"search\",\"arguments\":\"{\\\"q\\\":\"}}]},\"finish_reason\":null}],\"usage\":null}\n\n",
        "data: {\"id\":\"chatcmpl-456\",\"model\":\"gpt-4.1\",\"choices\":[{\"index\":0,\"delta\":{\"tool_calls\":[{\"index\":0,\"function\":{\"arguments\":\"\\\"aura\\\"}\"}}]},\"finish_reason\":\"tool_calls\"}],\"usage\":null}\n\n",
        "data: {\"id\":\"chatcmpl-456\",\"model\":\"gpt-4.1\",\"choices\":[],\"usage\":{\"prompt_tokens\":9,\"completion_tokens\":4}}\n\n",
        "data: [DONE]\n\n",
    ]);
    let (tx, rx) = oneshot::channel();
    let mut tee = TeeStream {
        inner: Box::pin(stream),
        adapter: StreamAdapter::new(Provider::OpenAi, OpenAiApi::ChatCompletions, "aura-gpt-4.1"),
        usage_tx: Some(tx),
        finished: false,
        pending_output: VecDeque::new(),
        provider_request_id: "req_openai_tool".to_string(),
    };

    let mut emitted = Vec::new();
    while let Some(chunk) = tee.next().await {
        emitted.push(String::from_utf8_lossy(&chunk.unwrap()).to_string());
    }

    let usage = rx.await.unwrap();
    assert_eq!(usage.output_tokens, 4);
    assert!(emitted
        .iter()
        .any(|chunk| chunk.contains("\"type\":\"tool_use\"")));
    assert!(emitted
        .iter()
        .any(|chunk| chunk.contains("\"partial_json\":\"{\\\"q\\\":\"")));
    assert!(emitted
        .iter()
        .any(|chunk| chunk.contains("\"partial_json\":\"\\\"aura\\\"}\"")));
    assert!(emitted
        .iter()
        .any(|chunk| chunk.contains("\"stop_reason\":\"tool_use\"")));
}

#[tokio::test]
async fn deepseek_stream_captures_cache_usage_aliases() {
    let stream = bytes_stream(vec![
        "data: {\"id\":\"deepseek-123\",\"model\":\"deepseek-v4-flash\",\"choices\":[{\"index\":0,\"delta\":{\"role\":\"assistant\",\"content\":\"OK\"},\"finish_reason\":\"stop\"}],\"usage\":null}\n\n",
        "data: {\"id\":\"deepseek-123\",\"model\":\"deepseek-v4-flash\",\"choices\":[],\"usage\":{\"prompt_tokens\":100,\"completion_tokens\":8,\"prompt_cache_miss_tokens\":30,\"prompt_cache_hit_tokens\":70}}\n\n",
        "data: [DONE]\n\n",
    ]);
    let (tx, rx) = oneshot::channel();
    let mut tee = TeeStream {
        inner: Box::pin(stream),
        adapter: StreamAdapter::new(
            Provider::DeepSeek,
            OpenAiApi::ChatCompletions,
            "aura-deepseek-v4-flash",
        ),
        usage_tx: Some(tx),
        finished: false,
        pending_output: VecDeque::new(),
        provider_request_id: "req_deepseek".to_string(),
    };

    while let Some(chunk) = tee.next().await {
        let _ = chunk.unwrap();
    }

    let usage = rx.await.unwrap();
    assert_eq!(usage.input_tokens, 100);
    assert_eq!(usage.output_tokens, 8);
    assert_eq!(usage.cache_creation_input_tokens, 30);
    assert_eq!(usage.cache_read_input_tokens, 70);
}
