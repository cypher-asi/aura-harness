//! Provider-aware SSE proxy with billing capture.
//!
//! Anthropic streams are passed through as-is while we parse usage metadata.
//! OpenAI chat-completion streams are translated into Anthropic-style `/v1/messages`
//! events so Aura clients can keep speaking one hosted protocol.

use std::collections::{BTreeMap, VecDeque};

use bytes::Bytes;
use serde_json::{json, Value};
use tokio::sync::oneshot;
use uuid::Uuid;

use crate::{
    billing,
    providers::{self, OpenAiApi, Provider},
};

mod anthropic;
mod google;
mod openai_chat;
mod openai_responses;

use self::anthropic::{AnthropicPassthrough, SseParser};
use self::google::GoogleStream;
use self::openai_chat::OpenAiCompatStream;
use self::openai_responses::OpenAiResponsesStream;

/// Token usage extracted from an SSE stream.
#[derive(Debug, Clone, Default)]
pub struct StreamUsage {
    pub input_tokens: u64,
    pub output_tokens: u64,
    pub cache_creation_input_tokens: u64,
    pub cache_creation_5m_input_tokens: u64,
    pub cache_creation_1h_input_tokens: u64,
    pub cache_read_input_tokens: u64,
    pub web_search_requests: u64,
    pub web_fetch_requests: u64,
    pub code_execution_requests: u64,
    pub service_tier: Option<String>,
    pub inference_geo: Option<String>,
    pub speed: Option<String>,
    pub provider_reported_cost_cents: Option<i64>,
    pub provider_reported_cost_microusd: Option<i64>,
    pub model: Option<String>,
    /// True only after the upstream protocol emitted a terminal success
    /// marker. Observed usage from interrupted streams is still billable,
    /// but those streams must not be persisted as completed assistant turns.
    pub completed: bool,
}

/// Proxy an SSE stream from the upstream provider to the client,
/// capturing billing data along the way.
pub fn proxy_stream(
    provider: Provider,
    api: OpenAiApi,
    requested_model: &str,
    upstream: reqwest::Response,
    provider_request_id: String,
) -> (
    impl futures_util::Stream<Item = Result<Bytes, std::convert::Infallible>>,
    oneshot::Receiver<StreamUsage>,
) {
    let (usage_tx, usage_rx) = oneshot::channel();
    let byte_stream = upstream.bytes_stream();

    let tee_stream = TeeStream {
        inner: Box::pin(byte_stream),
        adapter: StreamAdapter::new(provider, api, requested_model),
        usage_tx: Some(usage_tx),
        finished: false,
        pending_output: VecDeque::new(),
        provider_request_id,
    };

    (tee_stream, usage_rx)
}

/// A stream that either forwards raw Anthropic SSE bytes or emits translated
/// Anthropic-compatible SSE for OpenAI-backed models.
struct TeeStream<S> {
    inner: std::pin::Pin<Box<S>>,
    adapter: StreamAdapter,
    usage_tx: Option<oneshot::Sender<StreamUsage>>,
    finished: bool,
    pending_output: VecDeque<Bytes>,
    provider_request_id: String,
}

impl<S, E> futures_util::Stream for TeeStream<S>
where
    S: futures_util::Stream<Item = Result<Bytes, E>> + Unpin,
    E: std::error::Error + Send + Sync + 'static,
{
    type Item = Result<Bytes, std::convert::Infallible>;

    fn poll_next(
        mut self: std::pin::Pin<&mut Self>,
        cx: &mut std::task::Context<'_>,
    ) -> std::task::Poll<Option<Self::Item>> {
        if let Some(bytes) = self.pending_output.pop_front() {
            return std::task::Poll::Ready(Some(Ok(bytes)));
        }

        if self.finished {
            return std::task::Poll::Ready(None);
        }

        loop {
            match self.inner.as_mut().poll_next(cx) {
                std::task::Poll::Ready(Some(Ok(bytes))) => {
                    let mut emitted = VecDeque::new();
                    self.adapter.feed(bytes, &mut emitted);
                    self.pending_output.extend(emitted);
                    if let Some(next) = self.pending_output.pop_front() {
                        return std::task::Poll::Ready(Some(Ok(next)));
                    }
                }
                std::task::Poll::Ready(Some(Err(e))) => {
                    self.finished = true;
                    let terminal_error_emitted = self.adapter.terminal_error_emitted();
                    let usage = self.adapter.abort();
                    if let Some(tx) = self.usage_tx.take() {
                        let _ = tx.send(usage.clone());
                    }
                    // Some providers close the transport noisily after a
                    // protocol-level completion marker. Do not turn that
                    // into a retry that would duplicate a completed turn.
                    if usage.completed || terminal_error_emitted {
                        return std::task::Poll::Ready(None);
                    }
                    tracing::warn!(
                        error = %e,
                        provider_request_id = %self.provider_request_id,
                        "provider SSE transport closed before message completion"
                    );
                    return std::task::Poll::Ready(Some(Ok(interrupted_stream_error(
                        &self.provider_request_id,
                    ))));
                }
                std::task::Poll::Ready(None) => {
                    self.finished = true;
                    let mut emitted = VecDeque::new();
                    let terminal_error_emitted = self.adapter.terminal_error_emitted();
                    let usage = self.adapter.finish(&mut emitted);
                    self.pending_output.extend(emitted);
                    if usage.completed {
                        let model = usage.model.as_deref().unwrap_or("unknown");
                        let max_tokens = providers::max_context_tokens(model);
                        let context_usage = if max_tokens > 0 {
                            usage.input_tokens as f64 / max_tokens as f64
                        } else {
                            0.0
                        };

                        self.pending_output.push_back(Bytes::from(format!(
                            "event: x_context_usage\ndata: {{\"contextUsage\":{context_usage:.4},\"inputTokens\":{},\"outputTokens\":{},\"maxTokens\":{max_tokens}}}\n\n",
                            usage.input_tokens, usage.output_tokens
                        )));
                    } else if !terminal_error_emitted {
                        let provider_request_id = self.provider_request_id.clone();
                        self.pending_output
                            .push_back(interrupted_stream_error(&provider_request_id));
                    }

                    if let Some(tx) = self.usage_tx.take() {
                        let _ = tx.send(usage);
                    }

                    if let Some(next) = self.pending_output.pop_front() {
                        return std::task::Poll::Ready(Some(Ok(next)));
                    }

                    return std::task::Poll::Ready(None);
                }
                std::task::Poll::Pending => {
                    if let Some(next) = self.pending_output.pop_front() {
                        return std::task::Poll::Ready(Some(Ok(next)));
                    }
                    return std::task::Poll::Pending;
                }
            }
        }
    }
}

enum StreamAdapter {
    Anthropic(AnthropicPassthrough),
    OpenAi(OpenAiCompatStream),
    OpenAiResponses(OpenAiResponsesStream),
    Google(GoogleStream),
}

impl StreamAdapter {
    fn new(provider: Provider, api: OpenAiApi, requested_model: &str) -> Self {
        match provider {
            Provider::Anthropic => Self::Anthropic(AnthropicPassthrough {
                parser: SseParser::new(),
            }),
            Provider::OpenAi | Provider::Xai if api == OpenAiApi::Responses => {
                Self::OpenAiResponses(OpenAiResponsesStream::new(requested_model))
            }
            Provider::Moonshot => Self::OpenAi(OpenAiCompatStream::new(requested_model, true)),
            Provider::Fireworks if requested_model == "aura-kimi-k3" => {
                Self::OpenAi(OpenAiCompatStream::new(requested_model, true))
            }
            Provider::OpenAi | Provider::Xai | Provider::Fireworks | Provider::DeepSeek => {
                Self::OpenAi(OpenAiCompatStream::new(requested_model, false))
            }
            Provider::Google => Self::Google(GoogleStream::new(requested_model)),
        }
    }

    fn feed(&mut self, bytes: Bytes, output: &mut VecDeque<Bytes>) {
        match self {
            Self::Anthropic(adapter) => adapter.feed(bytes, output),
            Self::OpenAi(adapter) => adapter.feed(bytes, output),
            Self::OpenAiResponses(adapter) => adapter.feed(bytes, output),
            Self::Google(adapter) => adapter.feed(bytes, output),
        }
    }

    fn finish(&mut self, output: &mut VecDeque<Bytes>) -> StreamUsage {
        match self {
            Self::Anthropic(adapter) => adapter.finish(output),
            Self::OpenAi(adapter) => adapter.finish(output),
            Self::OpenAiResponses(adapter) => adapter.finish(output),
            Self::Google(adapter) => adapter.finish(output),
        }
    }

    /// Return usage observed before an interrupted stream without emitting
    /// synthetic success frames such as `message_stop`.
    fn abort(&mut self) -> StreamUsage {
        match self {
            Self::Anthropic(adapter) => adapter.parser.finalize(),
            Self::OpenAi(adapter) => {
                let mut usage = adapter.usage.clone();
                usage.completed = adapter.finalized && !adapter.terminal_error;
                usage
            }
            Self::OpenAiResponses(adapter) => {
                let mut usage = adapter.usage.clone();
                usage.completed = adapter.finalized && !adapter.terminal_error;
                usage
            }
            Self::Google(adapter) => {
                let mut usage = adapter.usage.clone();
                usage.completed = adapter.finalized && !adapter.terminal_error;
                usage
            }
        }
    }

    fn terminal_error_emitted(&self) -> bool {
        match self {
            Self::Anthropic(adapter) => adapter.parser.terminal_error,
            Self::OpenAi(adapter) => adapter.terminal_error,
            Self::OpenAiResponses(adapter) => adapter.terminal_error,
            Self::Google(adapter) => adapter.terminal_error,
        }
    }
}

fn interrupted_stream_error(provider_request_id: &str) -> Bytes {
    anthropic_sse(
        "error",
        json!({
            "type": "error",
            "error": {
                "type": "api_error",
                "message": "Provider stream interrupted before completion",
            },
            "request_id": provider_request_id,
        }),
    )
}

fn next_sse_event(buffer: &str) -> Option<(usize, usize)> {
    let event_end = buffer.find("\n\n").or_else(|| buffer.find("\r\n\r\n"))?;
    let delimiter_len = if buffer[event_end..].starts_with("\r\n\r\n") {
        4
    } else {
        2
    };
    Some((event_end, delimiter_len))
}

fn anthropic_sse(event_type: &str, payload: Value) -> Bytes {
    Bytes::from(format!("event: {event_type}\ndata: {payload}\n\n"))
}

fn map_openai_finish_reason(reason: Option<&str>) -> &'static str {
    match reason {
        Some("tool_calls") => "tool_use",
        Some("length") => "max_tokens",
        Some("stop") => "end_turn",
        Some("content_filter") => "end_turn",
        _ => "end_turn",
    }
}

#[cfg(test)]
mod tests;
