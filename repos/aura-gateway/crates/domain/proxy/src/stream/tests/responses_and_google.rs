//! Responses API (OpenAI, xAI) and Google Gemini stream translation.

use super::*;

#[tokio::test]
async fn google_stream_translates_text_tool_calls_and_usage() {
    let stream = bytes_stream(vec![
        "data: {\"candidates\":[{\"content\":{\"role\":\"model\",\"parts\":[{\"text\":\"Let me \"}]}}],\"usageMetadata\":{\"promptTokenCount\":11}}\n\n",
        "data: {\"candidates\":[{\"content\":{\"role\":\"model\",\"parts\":[{\"text\":\"search\"}]}}],\"modelVersion\":\"gemini-2.5-pro\"}\n\n",
        "data: {\"candidates\":[{\"content\":{\"role\":\"model\",\"parts\":[{\"functionCall\":{\"name\":\"search_repo\",\"args\":{\"query\":\"aura\"}}}]},\"finishReason\":\"STOP\"}],\"usageMetadata\":{\"promptTokenCount\":11,\"candidatesTokenCount\":6,\"thoughtsTokenCount\":3}}\n\n",
    ]);
    let (tx, rx) = oneshot::channel();
    let mut tee = TeeStream {
        inner: Box::pin(stream),
        adapter: StreamAdapter::new(
            Provider::Google,
            OpenAiApi::ChatCompletions,
            "aura-gemini-2-5-pro",
        ),
        usage_tx: Some(tx),
        finished: false,
        pending_output: VecDeque::new(),
        provider_request_id: "req_google".to_string(),
    };

    let mut seen = Vec::new();
    while let Some(chunk) = tee.next().await {
        seen.push(String::from_utf8_lossy(&chunk.unwrap()).to_string());
    }
    let joined = seen.join("");

    let usage = rx.await.unwrap();
    assert_eq!(usage.input_tokens, 11);
    // candidates (6) + thoughts (3) fold into output tokens.
    assert_eq!(usage.output_tokens, 9);
    assert!(joined.contains("message_start"));
    assert!(joined.contains("\"text_delta\""));
    assert!(joined.contains("Let me "));
    assert!(joined.contains("\"type\":\"tool_use\""));
    assert!(joined.contains("search_repo"));
    assert!(joined.contains("\"input_json_delta\""));
    assert!(joined.contains("\"stop_reason\":\"tool_use\""));
    assert!(joined.contains("x_context_usage"));
}

#[tokio::test]
async fn openai_responses_stream_translates_text_and_tool_calls() {
    let stream = bytes_stream(vec![
        "event: response.created\ndata: {\"type\":\"response.created\",\"response\":{\"id\":\"resp_1\",\"model\":\"gpt-5.6-sol\"}}\n\n",
        "event: response.output_text.delta\ndata: {\"type\":\"response.output_text.delta\",\"output_index\":0,\"item_id\":\"msg_1\",\"delta\":\"Hello\"}\n\n",
        "event: response.output_item.done\ndata: {\"type\":\"response.output_item.done\",\"output_index\":0,\"item\":{\"type\":\"message\",\"id\":\"msg_1\"}}\n\n",
        "event: response.output_item.added\ndata: {\"type\":\"response.output_item.added\",\"output_index\":1,\"item\":{\"type\":\"function_call\",\"id\":\"fc_1\",\"call_id\":\"call_1\",\"name\":\"search_repo\"}}\n\n",
        "event: response.function_call_arguments.delta\ndata: {\"type\":\"response.function_call_arguments.delta\",\"output_index\":1,\"item_id\":\"fc_1\",\"delta\":\"{\\\"query\\\":\"}\n\n",
        "event: response.function_call_arguments.delta\ndata: {\"type\":\"response.function_call_arguments.delta\",\"output_index\":1,\"item_id\":\"fc_1\",\"delta\":\"\\\"aura\\\"}\"}\n\n",
        "event: response.output_item.done\ndata: {\"type\":\"response.output_item.done\",\"output_index\":1,\"item\":{\"type\":\"function_call\",\"id\":\"fc_1\",\"call_id\":\"call_1\",\"name\":\"search_repo\"}}\n\n",
        "event: response.completed\ndata: {\"type\":\"response.completed\",\"response\":{\"id\":\"resp_1\",\"model\":\"gpt-5.6-sol\",\"usage\":{\"input_tokens\":21,\"output_tokens\":9,\"input_tokens_details\":{\"cached_tokens\":4,\"cache_write_tokens\":3},\"cost_in_usd_ticks\":250000000}}}\n\n",
    ]);
    let (tx, rx) = oneshot::channel();
    let mut tee = TeeStream {
        inner: Box::pin(stream),
        adapter: StreamAdapter::new(Provider::OpenAi, OpenAiApi::Responses, "aura-gpt-5-6-sol"),
        usage_tx: Some(tx),
        finished: false,
        pending_output: VecDeque::new(),
        provider_request_id: "req_responses".to_string(),
    };

    let mut emitted = Vec::new();
    while let Some(chunk) = tee.next().await {
        emitted.push(String::from_utf8_lossy(&chunk.unwrap()).to_string());
    }
    let joined = emitted.join("");

    assert!(
        joined.contains("message_start"),
        "missing message_start: {joined}"
    );
    assert!(
        joined.contains("\"type\":\"text\""),
        "missing text block: {joined}"
    );
    assert!(joined.contains("Hello"), "missing text delta: {joined}");
    assert!(
        joined.contains("\"type\":\"tool_use\""),
        "missing tool_use: {joined}"
    );
    assert!(
        joined.contains("search_repo"),
        "missing tool name: {joined}"
    );
    assert!(
        joined.contains("input_json_delta"),
        "missing args delta: {joined}"
    );
    assert!(
        joined.contains("\"stop_reason\":\"tool_use\""),
        "expected tool_use stop reason: {joined}"
    );
    assert!(
        joined.contains("message_stop"),
        "missing message_stop: {joined}"
    );

    let usage = rx.await.unwrap();
    assert_eq!(usage.input_tokens, 21);
    assert_eq!(usage.output_tokens, 9);
    assert_eq!(usage.cache_creation_input_tokens, 3);
    assert_eq!(usage.cache_read_input_tokens, 4);
    assert_eq!(usage.provider_reported_cost_cents, Some(3));
}

#[tokio::test]
async fn xai_responses_stream_uses_responses_adapter() {
    let stream = bytes_stream(vec![
        "event: response.created\ndata: {\"type\":\"response.created\",\"response\":{\"id\":\"resp_xai\",\"model\":\"grok-4.3\"}}\n\n",
        "event: response.output_text.delta\ndata: {\"type\":\"response.output_text.delta\",\"output_index\":0,\"item_id\":\"msg_1\",\"delta\":\"Grok\"}\n\n",
        "event: response.completed\ndata: {\"type\":\"response.completed\",\"response\":{\"id\":\"resp_xai\",\"model\":\"grok-4.3\",\"usage\":{\"input_tokens\":10,\"output_tokens\":2,\"cost_in_usd_ticks\":100000000}}}\n\n",
    ]);
    let (tx, rx) = oneshot::channel();
    let mut tee = TeeStream {
        inner: Box::pin(stream),
        adapter: StreamAdapter::new(Provider::Xai, OpenAiApi::Responses, "aura-grok-4-3"),
        usage_tx: Some(tx),
        finished: false,
        pending_output: VecDeque::new(),
        provider_request_id: "req_xai".to_string(),
    };

    let mut emitted = Vec::new();
    while let Some(chunk) = tee.next().await {
        emitted.push(String::from_utf8_lossy(&chunk.unwrap()).to_string());
    }
    let joined = emitted.join("");
    assert!(
        joined.contains("message_start"),
        "missing message_start: {joined}"
    );
    assert!(joined.contains("Grok"), "missing text delta: {joined}");

    let usage = rx.await.unwrap();
    assert_eq!(usage.model.as_deref(), Some("grok-4.3"));
    assert_eq!(usage.input_tokens, 10);
    assert_eq!(usage.output_tokens, 2);
    assert_eq!(usage.provider_reported_cost_cents, Some(1));
}
