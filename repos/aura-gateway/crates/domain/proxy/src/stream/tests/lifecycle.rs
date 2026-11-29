//! Stream lifecycle: passthrough, completion, interruption and transport errors.

use super::*;

#[tokio::test]
async fn anthropic_passthrough_preserves_stream_and_usage() {
    let stream = bytes_stream(vec![
        "event: message_start\ndata: {\"type\":\"message_start\",\"message\":{\"usage\":{\"input_tokens\":12,\"cache_creation_input_tokens\":8,\"cache_creation\":{\"ephemeral_5m_input_tokens\":3,\"ephemeral_1h_input_tokens\":5},\"cache_read_input_tokens\":20,\"service_tier\":\"standard\",\"inference_geo\":\"us\",\"speed\":\"fast\"},\"model\":\"aura-claude-sonnet-4-6\"}}\n\n",
        "event: message_delta\ndata: {\"type\":\"message_delta\",\"usage\":{\"output_tokens\":7,\"server_tool_use\":{\"web_search_requests\":2,\"web_fetch_requests\":1,\"code_execution_requests\":4}}}\n\n",
        "event: message_stop\ndata: {\"type\":\"message_stop\"}\n\n",
    ]);
    let (tx, rx) = oneshot::channel();
    let mut tee = TeeStream {
        inner: Box::pin(stream),
        adapter: StreamAdapter::new(
            Provider::Anthropic,
            OpenAiApi::ChatCompletions,
            "aura-claude-sonnet-4-6",
        ),
        usage_tx: Some(tx),
        finished: false,
        pending_output: VecDeque::new(),
        provider_request_id: "req_anthropic".to_string(),
    };

    let mut seen = Vec::new();
    while let Some(chunk) = tee.next().await {
        seen.push(String::from_utf8_lossy(&chunk.unwrap()).to_string());
    }

    let usage = rx.await.unwrap();
    assert_eq!(usage.input_tokens, 12);
    assert_eq!(usage.output_tokens, 7);
    assert_eq!(usage.cache_creation_5m_input_tokens, 3);
    assert_eq!(usage.cache_creation_1h_input_tokens, 5);
    assert_eq!(usage.cache_read_input_tokens, 20);
    assert_eq!(usage.web_search_requests, 2);
    assert_eq!(usage.web_fetch_requests, 1);
    assert_eq!(usage.code_execution_requests, 4);
    assert_eq!(usage.service_tier.as_deref(), Some("standard"));
    assert_eq!(usage.inference_geo.as_deref(), Some("us"));
    assert_eq!(usage.speed.as_deref(), Some("fast"));
    assert!(seen.iter().any(|chunk| chunk.contains("message_start")));
    assert!(seen.iter().any(|chunk| chunk.contains("x_context_usage")));
    assert!(usage.completed);
}

#[tokio::test]
async fn transport_failure_emits_structured_error_and_reports_incomplete_usage() {
    let stream = futures_util::stream::iter(vec![
        Ok::<Bytes, std::io::Error>(Bytes::from_static(
            b"event: message_start\ndata: {\"type\":\"message_start\",\"message\":{\"usage\":{\"input_tokens\":5},\"model\":\"claude-sonnet-5\"}}\n\n",
        )),
        Err(std::io::Error::new(
            std::io::ErrorKind::ConnectionReset,
            "connection closed before message completed",
        )),
    ]);
    let (tx, rx) = oneshot::channel();
    let mut tee = TeeStream {
        inner: Box::pin(stream),
        adapter: StreamAdapter::new(
            Provider::Anthropic,
            OpenAiApi::ChatCompletions,
            "aura-claude-sonnet-5",
        ),
        usage_tx: Some(tx),
        finished: false,
        pending_output: VecDeque::new(),
        provider_request_id: "req_interrupted".to_string(),
    };

    let mut emitted = Vec::new();
    while let Some(chunk) = tee.next().await {
        emitted.push(String::from_utf8_lossy(&chunk.unwrap()).to_string());
    }
    let joined = emitted.join("");
    assert!(joined.contains("Provider stream interrupted before completion"));
    assert!(joined.contains("req_interrupted"));
    assert!(!joined.contains("message_stop"));

    let usage = rx.await.unwrap();
    assert_eq!(usage.input_tokens, 5);
    assert!(!usage.completed);
}

#[tokio::test]
async fn clean_eof_without_completion_is_not_synthesized_as_success() {
    let stream = bytes_stream(vec![
        "data: {\"id\":\"chatcmpl-cut-off\",\"model\":\"gpt-4.1\",\"choices\":[{\"delta\":{\"content\":\"partial\"},\"finish_reason\":null}]}\n\n",
    ]);
    let (tx, rx) = oneshot::channel();
    let mut tee = TeeStream {
        inner: Box::pin(stream),
        adapter: StreamAdapter::new(Provider::OpenAi, OpenAiApi::ChatCompletions, "aura-gpt-4.1"),
        usage_tx: Some(tx),
        finished: false,
        pending_output: VecDeque::new(),
        provider_request_id: "req_clean_eof".to_string(),
    };

    let mut emitted = Vec::new();
    while let Some(chunk) = tee.next().await {
        emitted.push(String::from_utf8_lossy(&chunk.unwrap()).to_string());
    }
    let joined = emitted.join("");
    assert!(joined.contains("Provider stream interrupted before completion"));
    assert!(!joined.contains("message_stop"));
    assert!(!rx.await.unwrap().completed);
}

#[tokio::test]
async fn upstream_error_event_is_not_followed_by_duplicate_interruption_error() {
    let stream = bytes_stream(vec![
        "event: error\ndata: {\"type\":\"error\",\"error\":{\"message\":\"upstream failed\"}}\n\n",
    ]);
    let (tx, rx) = oneshot::channel();
    let mut tee = TeeStream {
        inner: Box::pin(stream),
        adapter: StreamAdapter::new(
            Provider::Anthropic,
            OpenAiApi::ChatCompletions,
            "aura-claude-sonnet-5",
        ),
        usage_tx: Some(tx),
        finished: false,
        pending_output: VecDeque::new(),
        provider_request_id: "req_upstream_error".to_string(),
    };

    let mut emitted = Vec::new();
    while let Some(chunk) = tee.next().await {
        emitted.push(String::from_utf8_lossy(&chunk.unwrap()).to_string());
    }
    let joined = emitted.join("");
    assert_eq!(joined.matches("event: error").count(), 1);
    assert!(!joined.contains("Provider stream interrupted before completion"));
    assert!(!rx.await.unwrap().completed);
}

#[tokio::test]
async fn noisy_transport_close_after_completion_does_not_trigger_retry() {
    let stream = futures_util::stream::iter(vec![
        Ok::<Bytes, std::io::Error>(Bytes::from_static(
            b"event: message_stop\ndata: {\"type\":\"message_stop\"}\n\n",
        )),
        Err(std::io::Error::new(
            std::io::ErrorKind::ConnectionReset,
            "late transport close",
        )),
    ]);
    let (tx, rx) = oneshot::channel();
    let mut tee = TeeStream {
        inner: Box::pin(stream),
        adapter: StreamAdapter::new(
            Provider::Anthropic,
            OpenAiApi::ChatCompletions,
            "aura-claude-sonnet-5",
        ),
        usage_tx: Some(tx),
        finished: false,
        pending_output: VecDeque::new(),
        provider_request_id: "req_completed".to_string(),
    };

    let mut emitted = Vec::new();
    while let Some(chunk) = tee.next().await {
        emitted.push(String::from_utf8_lossy(&chunk.unwrap()).to_string());
    }
    assert!(!emitted
        .join("")
        .contains("Provider stream interrupted before completion"));
    assert!(rx.await.unwrap().completed);
}
