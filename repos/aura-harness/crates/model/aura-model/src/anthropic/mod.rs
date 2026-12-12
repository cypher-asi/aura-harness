//! Anthropic provider implementation.
//!
//! Uses `reqwest` directly to communicate with the Anthropic API.
//! This approach is more reliable than SDK wrappers which may have
//! incompatible or private internal types.
//!
//! Supports both synchronous and streaming completions via SSE.

mod api_types;
mod config;
mod convert;
mod origin_tag;
mod provider;
mod sse;

pub use config::{anthropic_api_base, openrouter_api_base, AnthropicConfig, ENV_FALLBACK_MODEL};
pub use provider::exp_backoff_with_jitter;

use crate::error::ReasonerError;
use crate::fresh_client::ClientSlot;
use aura_core_types::ErrorChain;
use std::time::Duration;

// ============================================================================
// Internal Error Classification (for retry logic)
// ============================================================================

#[derive(Debug)]
enum ApiError {
    /// 429 / 529 — retryable with backoff, then fallback.
    ///
    /// `retry_after` captures any hint the upstream gave us (either the
    /// HTTP `Retry-After` header or a parsed value from the body). When
    /// present, the retry loop must sleep at least that long before the
    /// next attempt so we do not land inside the rate-limit window again.
    Overloaded {
        status: u16,
        message: String,
        retry_after: Option<Duration>,
    },
    /// 402 — stop immediately, no retry or fallback.
    InsufficientCredits(String),
    /// A 429 whose limit resets later than any retry waits for — stop
    /// immediately, no retry or fallback.
    LimitReached(Box<crate::LimitReached>),
    /// 403 / 503 with managed edge WAF HTML — retryable with a tighter
    /// body cap so body-size WAF rules can clear on the next attempt.
    CloudflareBlock {
        message: String,
        wire_body_bytes: Option<usize>,
    },
    /// Generic transient upstream 5xx — 500 / 502 / 503 (non-Cloudflare) /
    /// 504. Mapped to a retryable class so a single provider blip doesn't
    /// immediately surface a terminal `LLM error: ...` to the dev loop.
    /// When retries are exhausted this falls back to
    /// [`ReasonerError::Transient`] via the `From<ApiError>` impl —
    /// callers that branch on retry classification can match the
    /// dedicated variant rather than predicating over the status range,
    /// while existing `Display` text is unchanged.
    TransientServer { status: u16, message: String },
    /// Transport failed before any model output was delivered to the caller.
    /// Keep this internal: exhausted retries must not trigger another retry
    /// budget in a caller or the buffered streaming wrapper.
    Transport(ReasonerError),
    /// Any other failure.
    Other(ReasonerError),
}

impl From<ApiError> for ReasonerError {
    fn from(e: ApiError) -> Self {
        match e {
            ApiError::Overloaded {
                message,
                retry_after,
                ..
            } => Self::RateLimited {
                message: format_rate_limited_message(&message, retry_after),
                retry_after,
            },
            ApiError::InsufficientCredits(msg) => Self::InsufficientCredits(msg),
            ApiError::LimitReached(limit) => Self::LimitReached(limit),
            // Managed edge WAF blocks are transient — encode that
            // classification in the variant rather than expecting
            // downstream code to special-case status 403 messages.
            ApiError::CloudflareBlock { message, .. } => Self::Transient {
                status: 403,
                message,
                retry_after: None,
            },
            ApiError::TransientServer { status, message } => Self::Transient {
                status,
                message,
                retry_after: None,
            },
            ApiError::Transport(e) | ApiError::Other(e) => e,
        }
    }
}

/// Format a rate-limited message that always surfaces a `retry after N seconds`
/// hint when one was reported by the upstream. The proxy's own body message
/// usually already contains this phrasing, so we avoid duplicating it.
fn format_rate_limited_message(message: &str, retry_after: Option<Duration>) -> String {
    match retry_after {
        Some(delay) if !message.to_ascii_lowercase().contains("retry after") => {
            format!("{message} (retry after {} seconds)", delay.as_secs().max(1))
        }
        _ => message.to_string(),
    }
}

fn is_cloudflare_html(body: &str) -> bool {
    if !body.contains("<!DOCTYPE html") {
        return false;
    }

    let body_lower = body.to_ascii_lowercase();
    body_lower.contains("cloudflare")
        || body_lower.contains("oldie")
        || body_lower.contains("web application firewall")
        || body_lower.contains("your request was blocked")
}

// ============================================================================
// Reasoning Origin
// ============================================================================

/// Signature prefix marking thinking blocks produced through OpenRouter.
///
/// The text after the prefix is OpenRouter's own signature, which is what
/// gets echoed back to OpenRouter; other providers never see these blocks.
pub const OPENROUTER_REASONING_PREFIX: &str = "openrouter:";

/// Which backend an [`AnthropicProvider`] talks to, and therefore which
/// thinking blocks in a mixed-provider conversation it may replay.
///
/// Reasoning is only valid for the provider that produced it: a foreign
/// signature fails verification (or leaks another vendor's opaque state),
/// so each origin keeps only the thinking blocks it can accept.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum ReasoningOrigin {
    /// aura-gateway or the public Anthropic API. Only Anthropic-signed
    /// thinking is sent; unsigned thinking is rejected by the API and is
    /// dropped along with OpenAI and OpenRouter reasoning.
    #[default]
    Anthropic,
    /// A local Messages-compatible server (e.g. Ollama). Signatures are
    /// not verified, so everything except OpenAI and OpenRouter reasoning
    /// is sent as-is.
    Local,
    /// OpenRouter. Only blocks tagged with [`OPENROUTER_REASONING_PREFIX`]
    /// are sent, with the prefix stripped from the signature.
    OpenRouter,
}

// ============================================================================
// Provider Implementation
// ============================================================================

/// Anthropic model provider.
///
/// Implements `ModelProvider` for the Anthropic API using direct HTTP calls.
/// Includes built-in retry with exponential backoff for overloaded (429/529)
/// errors and automatic fallback to a secondary model.
pub struct AnthropicProvider {
    client: ClientSlot,
    // Streaming requests use an idle deadline, not a total body deadline.
    streaming_client: ClientSlot,
    config: AnthropicConfig,
    // Non-Claude models are normally buffered because the router only
    // speaks Anthropic SSE for Claude upstreams.
    sse_for_all_models: bool,
    // aura-gateway accepts body fields the public Anthropic API rejects.
    router_body_extensions: bool,
    // Decides which thinking blocks may be replayed to this backend.
    reasoning_origin: ReasoningOrigin,
}

impl AnthropicProvider {
    /// Create a new Anthropic provider.
    ///
    /// # Errors
    ///
    /// Returns error if client creation fails.
    pub fn new(config: AnthropicConfig) -> Result<Self, ReasonerError> {
        let failed = |e: reqwest::Error| {
            ReasonerError::Internal(format!("HTTP client creation failed: {}", ErrorChain(&e)))
        };
        let timeout = std::time::Duration::from_millis(config.timeout_ms);
        let client = ClientSlot::new(move || {
            reqwest::Client::builder()
                .connect_timeout(std::time::Duration::from_secs(15))
                .timeout(timeout)
                .tcp_keepalive(std::time::Duration::from_secs(30))
                .build()
        })
        .map_err(failed)?;
        let streaming_client = ClientSlot::new(|| {
            reqwest::Client::builder()
                .connect_timeout(std::time::Duration::from_secs(15))
                .tcp_keepalive(std::time::Duration::from_secs(30))
                .build()
        })
        .map_err(failed)?;
        Ok(Self {
            client,
            streaming_client,
            config,
            sse_for_all_models: false,
            router_body_extensions: true,
            reasoning_origin: ReasoningOrigin::default(),
        })
    }

    /// Set which backend this provider talks to, so only thinking blocks
    /// that backend produced are replayed. Defaults to
    /// [`ReasoningOrigin::Anthropic`].
    #[must_use]
    pub const fn with_reasoning_origin(mut self, origin: ReasoningOrigin) -> Self {
        self.reasoning_origin = origin;
        self
    }

    /// Send only fields the public Anthropic Messages API accepts, for
    /// direct (non-router) endpoints.
    #[must_use]
    pub const fn without_router_body_extensions(mut self) -> Self {
        self.router_body_extensions = false;
        self
    }

    /// Use Anthropic SSE streaming for every model, not only Claude-family
    /// ones. For endpoints that natively speak the Messages API for all of
    /// their models (e.g. a local Ollama server).
    #[must_use]
    pub const fn with_sse_for_all_models(mut self) -> Self {
        self.sse_for_all_models = true;
        self
    }

    /// Create from environment variables.
    ///
    /// # Errors
    ///
    /// Returns error if HTTP client creation fails.
    pub fn from_env() -> Result<Self, ReasonerError> {
        Self::new(AnthropicConfig::from_env())
    }

    /// Open new connections for the calls to come.
    pub(crate) fn renew_clients(&self) {
        self.client.renew();
        self.streaming_client.renew();
    }

    /// Build the ordered model fallback chain.
    pub(crate) fn model_chain(&self, primary: &str) -> Vec<String> {
        let mut models = vec![primary.to_string()];
        if let Some(ref fb) = self.config.fallback_model {
            if fb != primary {
                models.push(fb.clone());
            }
        }
        models
    }
}

#[cfg(test)]
mod tests;

#[cfg(test)]
mod cache_scope_tests;

#[cfg(test)]
mod transport_tests;

#[cfg(test)]
mod effort_capability_tests;
