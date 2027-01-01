//! Responses API client for ChatGPT and Grok plans.
//!
//! Used behind [`crate::CredentialedProvider`], which supplies the
//! linked plan access token. Always streams with `store: false`; reasoning
//! state is carried between turns inside thinking-block signatures.

mod convert;
mod decode;
mod errors;
#[cfg(test)]
mod optional_tools_tests;
#[cfg(test)]
mod tests;

use std::collections::VecDeque;
use std::time::{Duration, Instant};

use async_trait::async_trait;
use aura_core_types::ErrorChain;
use bytes::Bytes;
use futures_util::{Stream, StreamExt};
use serde_json::Value;

use crate::fresh_client::ClientSlot;
use crate::{
    ContentBlock, ModelProvider, ModelRequest, ModelResponse, ReasonerError, StreamAccumulator,
    StreamEvent, StreamEventStream,
};
use decode::Decoder;

/// Codex Responses API base; override with `AURA_CHATGPT_API_URL`.
/// Requests are `POST {base}/responses`.
pub const DEFAULT_API_BASE: &str = "https://chatgpt.com/backend-api/codex";

/// Codex API base: `AURA_CHATGPT_API_URL`, else [`DEFAULT_API_BASE`].
#[must_use]
pub fn chatgpt_api_base() -> String {
    std::env::var("AURA_CHATGPT_API_URL")
        .ok()
        .filter(|v| !v.trim().is_empty())
        .unwrap_or_else(|| DEFAULT_API_BASE.to_string())
}

/// Grok CLI chat proxy base; override with `AURA_GROK_API_URL`.
pub const DEFAULT_GROK_API_BASE: &str = "https://cli-chat-proxy.grok.com/v1";

/// Grok API base: `AURA_GROK_API_URL`, else [`DEFAULT_GROK_API_BASE`].
#[must_use]
pub fn grok_api_base() -> String {
    std::env::var("AURA_GROK_API_URL")
        .ok()
        .filter(|v| !v.trim().is_empty())
        .unwrap_or_else(|| DEFAULT_GROK_API_BASE.to_string())
}

// The wire format is shared, but encrypted reasoning belongs to its issuer.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
enum ResponsesPlan {
    #[default]
    Chatgpt,
    Grok,
}

impl ResponsesPlan {
    const fn name(self) -> &'static str {
        match self {
            Self::Chatgpt => "ChatGPT",
            Self::Grok => "Grok",
        }
    }

    const fn prefix(self) -> &'static str {
        match self {
            Self::Chatgpt => "openai-responses:",
            Self::Grok => "grok-responses:",
        }
    }

    const fn plan(self) -> crate::Plan {
        match self {
            Self::Chatgpt => crate::Plan::Chatgpt,
            Self::Grok => crate::Plan::Grok,
        }
    }
}

const IDLE_TIMEOUT: Duration = Duration::from_secs(300);

/// Whether `block` is replayable OpenAI reasoning (and therefore must
/// not be sent to other providers).
#[must_use]
pub fn is_openai_reasoning(block: &ContentBlock) -> bool {
    matches!(
        block,
        ContentBlock::Thinking { signature: Some(sig), .. } if sig.starts_with(ResponsesPlan::Chatgpt.prefix()) || sig.starts_with(ResponsesPlan::Grok.prefix())
    )
}

fn encode_reasoning(plan: ResponsesPlan, items: &[Value]) -> Option<String> {
    if items.is_empty() {
        return None;
    }
    let json = serde_json::to_string(items).ok()?;
    Some(format!("{}{json}", plan.prefix()))
}

fn reasoning_items(plan: ResponsesPlan, signature: &str) -> Option<Vec<Value>> {
    let json = signature.strip_prefix(plan.prefix())?;
    serde_json::from_str(json).ok()
}

/// Streams `POST {base}/responses`.
pub struct OpenAiResponsesProvider {
    client: ClientSlot,
    plan: ResponsesPlan,
    base_url: String,
}

impl OpenAiResponsesProvider {
    /// # Errors
    ///
    /// Returns an error if the HTTP client cannot be built.
    pub fn new(base_url: impl Into<String>) -> Result<Self, ReasonerError> {
        Self::for_plan(base_url, ResponsesPlan::Chatgpt)
    }

    pub(crate) fn grok() -> Result<Self, ReasonerError> {
        Self::for_plan(grok_api_base(), ResponsesPlan::Grok)
    }

    fn for_plan(base_url: impl Into<String>, plan: ResponsesPlan) -> Result<Self, ReasonerError> {
        let client = ClientSlot::new(|| {
            reqwest::Client::builder()
                .connect_timeout(Duration::from_secs(30))
                .build()
        })
        .map_err(|e| ReasonerError::Internal(format!("http client: {}", ErrorChain(&e))))?;
        Ok(Self {
            client,
            plan,
            base_url: base_url.into().trim_end_matches('/').to_string(),
        })
    }

    /// Base URL from [`chatgpt_api_base`].
    ///
    /// # Errors
    ///
    /// Returns an error if the HTTP client cannot be built.
    pub fn from_env() -> Result<Self, ReasonerError> {
        Self::new(chatgpt_api_base())
    }

    async fn open(&self, request: &ModelRequest) -> Result<reqwest::Response, ReasonerError> {
        let token = request
            .auth_token
            .as_deref()
            .ok_or_else(|| ReasonerError::Api {
                status: 401,
                message: format!("no {} credential attached to the request", self.plan.name()),
            })?;
        let mut builder = self
            .client
            .get()
            .post(format!("{}/responses", self.base_url))
            .bearer_auth(token)
            .header("accept", "text/event-stream")
            .json(&convert::request_body(request, self.plan));
        for (name, value) in &request.extra_headers {
            builder = builder.header(name.as_str(), value.as_str());
        }
        let response = tokio::time::timeout(IDLE_TIMEOUT, builder.send())
            .await
            .map_err(|_| ReasonerError::Timeout)?
            .map_err(|e| ReasonerError::Request(ErrorChain(&e.without_url()).to_string()))?;
        if response.status().is_success() {
            return Ok(response);
        }
        Err(errors::http_error(response, self.plan).await)
    }
}

type ByteStream = std::pin::Pin<Box<dyn Stream<Item = reqwest::Result<Bytes>> + Send>>;

struct SseState {
    body: ByteStream,
    buffer: Vec<u8>,
    decoder: Decoder,
    pending: VecDeque<StreamEvent>,
    done: bool,
}

impl SseState {
    fn drain_blocks(&mut self, flush: bool) {
        loop {
            let normalized = self.buffer.windows(2).position(|w| w == b"\n\n");
            let (end, skip) = match normalized {
                Some(pos) => (pos, 2),
                None if flush && !self.buffer.is_empty() => (self.buffer.len(), 0),
                None => return,
            };
            let block: Vec<u8> = self.buffer.drain(..end + skip).take(end).collect();
            self.decode_block(&String::from_utf8_lossy(&block));
        }
    }

    fn decode_block(&mut self, block: &str) {
        let data: Vec<&str> = block
            .lines()
            .filter_map(|line| line.strip_prefix("data:"))
            .map(|rest| rest.strip_prefix(' ').unwrap_or(rest))
            .collect();
        if data.is_empty() {
            return;
        }
        let data = data.join("\n");
        if data.trim() == "[DONE]" {
            return;
        }
        match serde_json::from_str::<Value>(&data) {
            Ok(event) => self.pending.extend(self.decoder.event(&event)),
            Err(e) => tracing::warn!(error = %e, "ignoring malformed Responses SSE frame"),
        }
    }

    fn end(&mut self, reason: &str) {
        self.done = true;
        self.drain_blocks(true);
        if !self.decoder.finished() {
            self.pending.push_back(StreamEvent::Error {
                message: reason.to_string(),
                request_id: None,
            });
        }
    }
}

fn http_meta(response: &reqwest::Response, plan: ResponsesPlan) -> StreamEvent {
    let request_id = response
        .headers()
        .get("x-request-id")
        .and_then(|v| v.to_str().ok())
        .map(str::to_string);
    StreamEvent::HttpMeta {
        request_id,
        plan_usage: crate::plan_usage::from_headers_now(response.headers())
            .into_iter()
            .filter(|usage| usage.plan == plan.plan())
            .collect(),
    }
}

fn sse_stream(response: reqwest::Response, model: &str, plan: ResponsesPlan) -> StreamEventStream {
    let provider = plan.name();
    let mut pending = VecDeque::new();
    pending.push_back(http_meta(&response, plan));
    let state = SseState {
        body: Box::pin(response.bytes_stream()),
        buffer: Vec::new(),
        decoder: Decoder::new(model, plan),
        pending,
        done: false,
    };
    Box::pin(futures_util::stream::unfold(
        state,
        move |mut s| async move {
            loop {
                if let Some(event) = s.pending.pop_front() {
                    return Some((Ok(event), s));
                }
                if s.done {
                    return None;
                }
                match tokio::time::timeout(IDLE_TIMEOUT, s.body.next()).await {
                    Ok(Some(Ok(chunk))) => {
                        s.buffer
                            .extend(chunk.iter().copied().filter(|&b| b != b'\r'));
                        s.drain_blocks(false);
                    }
                    Ok(Some(Err(e))) => {
                        s.end(&format!(
                            "{provider} stream: {}",
                            ErrorChain(&e.without_url())
                        ));
                    }
                    Ok(None) => s.end(&format!(
                        "{provider} stream ended before the response completed"
                    )),
                    Err(_) => s.end(&format!("{provider} stream idle for too long")),
                }
            }
        },
    ))
}

#[async_trait]
impl ModelProvider for OpenAiResponsesProvider {
    fn name(&self) -> &'static str {
        "openai-responses"
    }

    async fn complete(&self, request: ModelRequest) -> Result<ModelResponse, ReasonerError> {
        let started = Instant::now();
        let mut stream = self.complete_streaming(request).await?;
        let mut accumulator = StreamAccumulator::new();
        while let Some(event) = stream.next().await {
            accumulator.process(&event?);
        }
        let latency = u64::try_from(started.elapsed().as_millis()).unwrap_or(u64::MAX);
        accumulator.into_response(0, latency)
    }

    async fn complete_streaming(
        &self,
        request: ModelRequest,
    ) -> Result<StreamEventStream, ReasonerError> {
        let response = self.open(&request).await?;
        let is_json = response
            .headers()
            .get("content-type")
            .and_then(|v| v.to_str().ok())
            .is_some_and(|v| v.contains("json"));
        if !is_json {
            return Ok(sse_stream(response, request.model.as_str(), self.plan));
        }
        let meta = http_meta(&response, self.plan);
        let body: Value = response.json().await.map_err(|e| {
            ReasonerError::Parse(format!("{} response: {}", self.plan.name(), ErrorChain(&e)))
        })?;
        let events = Decoder::new(request.model.as_str(), self.plan).response_object(&body);
        Ok(Box::pin(futures_util::stream::iter(
            std::iter::once(meta).chain(events).map(Ok),
        )))
    }

    async fn health_check(&self) -> bool {
        true
    }

    fn drop_connections(&self) {
        self.client.renew();
    }
}
