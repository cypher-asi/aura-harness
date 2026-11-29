//! A failed model call laid out for its record: what kind of failure it
//! was, the provider's status, error type and words, and when to try
//! again.

use crate::error::{message_indicates_context_overflow, ReasonerError};
use crate::limit::LimitReached;
use crate::RetryInfo;
use aura_core_types::time::format_duration;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::time::Duration;

/// Most bytes of the provider's words a report keeps.
const MAX_PROVIDER_MESSAGE: usize = 300;

/// What kind of failure a model call met.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ErrorKind {
    /// A plan's or an account's usage limit ran out until later.
    LimitReached,
    /// Too many requests for now (429).
    RateLimited,
    /// The model is overloaded (529).
    Overloaded,
    /// No credits left (402).
    InsufficientCredits,
    /// The sign-in was refused (401).
    Unauthorized,
    /// The route refused the request (403).
    Forbidden,
    /// No such model or route (404).
    NotFound,
    /// The provider refused the request as it was (400, 422).
    BadRequest,
    /// The conversation does not fit the model's context.
    PromptTooLong,
    /// The account behind the route could not serve it (the router's 424).
    ProviderUnavailable,
    /// The provider failed (5xx).
    ServerError,
    /// The router's firewall blocked the request.
    CloudflareBlock,
    /// The connection failed.
    Network,
    /// No answer in time.
    Timeout,
    /// The response stream broke off.
    StreamInterrupted,
    /// The response did not parse.
    Parse,
    /// The request broke the harness's contract and was not sent.
    ContractViolation,
    /// Anything else.
    Internal,
}

impl ErrorKind {
    /// Whether trying the call again soon may work.
    #[must_use]
    pub const fn retryable(self) -> bool {
        matches!(
            self,
            Self::RateLimited
                | Self::Overloaded
                | Self::ServerError
                | Self::CloudflareBlock
                | Self::Network
                | Self::Timeout
                | Self::StreamInterrupted
        )
    }

    /// The failure in words, as its summary begins.
    const fn headline(self) -> &'static str {
        match self {
            Self::LimitReached => "Usage limit reached",
            Self::RateLimited => "Rate limited",
            Self::Overloaded => "The model is overloaded",
            Self::InsufficientCredits => "No credits left",
            Self::Unauthorized => "The sign-in was refused",
            Self::Forbidden => "The route refused the request",
            Self::NotFound => "No such model or route",
            Self::BadRequest => "The provider refused the request",
            Self::PromptTooLong => "The conversation is too long for the model",
            Self::ProviderUnavailable => "The route's provider account is unavailable",
            Self::ServerError => "The model provider failed",
            Self::CloudflareBlock => "The router's firewall blocked the request",
            Self::Network => "Could not reach the model",
            Self::Timeout => "The model did not answer in time",
            Self::StreamInterrupted => "The model's answer broke off",
            Self::Parse => "The model's answer did not parse",
            Self::ContractViolation => "The request broke the harness's contract and was not sent",
            Self::Internal => "The model call failed",
        }
    }

    /// The kind of an HTTP refusal with `status` whose error type is
    /// `provider_type`.
    fn of_status(status: u16, provider_type: Option<&str>) -> Self {
        match (status, provider_type) {
            (_, Some("overloaded_error")) | (529, _) => Self::Overloaded,
            (429, _) => Self::RateLimited,
            (402, _) => Self::InsufficientCredits,
            (401, _) => Self::Unauthorized,
            (403, _) => Self::Forbidden,
            (404, _) => Self::NotFound,
            (413, _) => Self::PromptTooLong,
            (424, _) => Self::ProviderUnavailable,
            (408, _) => Self::Timeout,
            (500..=599, _) => Self::ServerError,
            (400..=499, _) => Self::BadRequest,
            _ => Self::Internal,
        }
    }

    /// The kind of an error event in a response stream with type
    /// `provider_type` and words `words`.
    fn of_stream(provider_type: Option<&str>, words: &str) -> Self {
        match provider_type {
            Some("overloaded_error") => Self::Overloaded,
            Some("rate_limit_error") => Self::RateLimited,
            Some("api_error") => Self::ServerError,
            Some("authentication_error") => Self::Unauthorized,
            Some("permission_error") => Self::Forbidden,
            Some("not_found_error") => Self::NotFound,
            Some("billing_error") => Self::InsufficientCredits,
            Some("request_too_large") => Self::PromptTooLong,
            Some("invalid_request_error") if message_indicates_context_overflow(words) => {
                Self::PromptTooLong
            }
            Some("invalid_request_error") => Self::BadRequest,
            _ => Self::StreamInterrupted,
        }
    }
}

/// A failed model call laid out for its record.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ErrorReport {
    /// What kind of failure it was.
    pub kind: ErrorKind,
    /// One line for the user: what happened, and what to expect.
    pub summary: String,
    /// The HTTP status the provider answered with.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub status: Option<u16>,
    /// The provider's error type (`rate_limit_error`, `overloaded_error`, ...).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub provider_type: Option<String>,
    /// The provider's error code, when it sent one.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub provider_code: Option<String>,
    /// The provider's own words, shortened.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub provider_message: Option<String>,
    /// The provider's id for the request.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub request_id: Option<String>,
    /// How long the provider asked to wait, in seconds.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub retry_after_s: Option<u64>,
    /// When the limit that ran out resets, in Unix seconds.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub resets_at: Option<u64>,
    /// The limit window that ran out (`5h`, `7d`, ...).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub window: Option<String>,
    /// Whether trying the call again soon may work.
    pub retryable: bool,
}

impl ErrorReport {
    fn new(kind: ErrorKind) -> Self {
        Self {
            kind,
            summary: String::new(),
            status: None,
            provider_type: None,
            provider_code: None,
            provider_message: None,
            request_id: None,
            retry_after_s: None,
            resets_at: None,
            window: None,
            retryable: kind.retryable(),
        }
    }

    /// The report with its summary written from its kind, status and
    /// the provider's words.
    fn summarized(mut self) -> Self {
        let headline = match self.status {
            Some(status) => format!("{} ({status})", self.kind.headline()),
            None => self.kind.headline().to_string(),
        };
        self.summary = match &self.provider_message {
            Some(words) => format!("{headline}: {words}"),
            None => format!("{headline}."),
        };
        self
    }

    /// A usage limit that ran out.
    #[must_use]
    pub fn limit(limit: &LimitReached) -> Self {
        let words = ProviderWords::parse(&limit.message);
        Self {
            summary: limit.to_string(),
            status: Some(limit.status),
            provider_type: words.error_type,
            provider_code: words.code,
            provider_message: words.message,
            request_id: limit.request_id.clone().or(words.request_id),
            retry_after_s: limit.wait.map(|wait| wait.as_secs()),
            resets_at: limit.resets_at,
            window: limit.window.clone(),
            ..Self::new(ErrorKind::LimitReached)
        }
    }

    /// An error event in a response stream, `message` as the stream
    /// gave it (`overloaded_error: Overloaded`) and `request_id` the
    /// provider's id for the request, when it sent one.
    #[must_use]
    pub fn stream(message: &str, request_id: Option<&str>) -> Self {
        let (provider_type, words) = match message.split_once(": ") {
            Some((kind, words)) if is_error_type(kind) => (Some(kind), words),
            _ => (None, message),
        };
        Self {
            provider_type: provider_type.map(str::to_string),
            provider_message: shortened(words),
            request_id: request_id.map(str::to_string),
            ..Self::new(ErrorKind::of_stream(provider_type, words))
        }
        .summarized()
    }

    /// A response stream dropped before it ended, `reason` saying why.
    #[must_use]
    pub fn dropped(reason: &str) -> Self {
        Self {
            summary: reason.to_string(),
            ..Self::new(ErrorKind::StreamInterrupted)
        }
    }

    /// A call that got no answer within `after`; `last_retry` is the
    /// last retry its provider announced, when it retried.
    #[must_use]
    pub fn timed_out(after: Duration, last_retry: Option<&RetryInfo>) -> Self {
        let within = format_duration(after.as_secs().max(1));
        let summary = match last_retry {
            Some(retry) => format!(
                "The model did not answer within {within}; it was retrying after {} (attempt {}).",
                retry.cause(),
                retry.attempt
            ),
            None => format!("The model did not answer within {within}."),
        };
        Self {
            summary,
            provider_message: last_retry.and_then(|retry| retry.message.clone()),
            ..Self::new(ErrorKind::Timeout)
        }
    }

    /// A refusal with `status` whose message is `message`, as the
    /// providers format theirs.
    fn refusal(status: u16, message: &str) -> Self {
        let words = ProviderWords::parse(message);
        let status = words.status.unwrap_or(status);
        let kind = if message_indicates_context_overflow(message) {
            ErrorKind::PromptTooLong
        } else {
            ErrorKind::of_status(status, words.error_type.as_deref())
        };
        Self {
            status: Some(status),
            provider_type: words.error_type,
            provider_code: words.code,
            provider_message: words.message,
            request_id: words.request_id,
            ..Self::new(kind)
        }
    }

    /// A failure with no provider answer behind it, `words` saying what
    /// happened.
    fn plain(kind: ErrorKind, words: &str) -> Self {
        let kind = if message_indicates_context_overflow(words) {
            ErrorKind::PromptTooLong
        } else {
            kind
        };
        Self {
            provider_message: shortened(words),
            ..Self::new(kind)
        }
        .summarized()
    }
}

impl ReasonerError {
    /// The failure laid out for its record.
    #[must_use]
    pub fn report(&self) -> ErrorReport {
        match self {
            Self::LimitReached(limit) => ErrorReport::limit(limit),
            Self::RateLimited {
                message,
                retry_after,
            } => ErrorReport {
                retry_after_s: retry_after.map(|wait| wait.as_secs()),
                ..ErrorReport::refusal(429, message)
            }
            .summarized(),
            Self::InsufficientCredits(message) => ErrorReport::refusal(402, message).summarized(),
            Self::Transient {
                status,
                message,
                retry_after,
            } => {
                let mut report = ErrorReport::refusal(*status, message);
                if *status == 403 && message.contains("Cloudflare") {
                    report.kind = ErrorKind::CloudflareBlock;
                    report.retryable = true;
                }
                report.retry_after_s = retry_after.map(|wait| wait.as_secs());
                report.summarized()
            }
            Self::Api { status, message } => ErrorReport::refusal(*status, message).summarized(),
            Self::Request(message) => ErrorReport::plain(ErrorKind::Network, message),
            Self::Timeout => ErrorReport::new(ErrorKind::Timeout).summarized(),
            Self::Parse(message) => ErrorReport::plain(ErrorKind::Parse, message),
            Self::StreamAbortedWithPartial { reason, .. } => {
                ErrorReport::plain(ErrorKind::StreamInterrupted, reason)
            }
            Self::ModelRequestContractViolation(violation) => {
                ErrorReport::plain(ErrorKind::ContractViolation, &violation.to_string())
            }
            Self::Internal(message) => ErrorReport::plain(ErrorKind::Internal, message),
        }
    }
}

impl RetryInfo {
    /// What the failed attempt met, in words: `a 529 overload`, `a 429
    /// rate limit`, `a failed connection`, ...
    #[must_use]
    pub fn cause(&self) -> String {
        let status = self
            .status
            .map_or_else(String::new, |status| format!("{status} "));
        match self.reason.as_str() {
            "rate_limited_429" => format!("a {status}rate limit"),
            "overloaded_529" => format!("a {status}overload"),
            "upstream_5xx" => format!("a {status}server error"),
            "cloudflare_block" => "a Cloudflare block".to_string(),
            "transport_timeout" => "a connection timeout".to_string(),
            "transport" => "a failed connection".to_string(),
            other => other.replace('_', " "),
        }
    }

    /// The retry as the user is told while it waits: `Retrying in 4s
    /// after a 529 overload (attempt 3)`.
    #[must_use]
    pub fn progress_message(&self) -> String {
        let wait = format_duration(self.wait_ms.div_ceil(1000).max(1));
        format!(
            "Retrying in {wait} after {} (attempt {})",
            self.cause(),
            self.attempt
        )
    }
}

/// What a provider's error message says, as the harness formats them:
/// `Model provider API error: 429 Too Many Requests - {json}`, `429 Too
/// Many Requests - {json}`, or the provider's words alone.
#[derive(Debug, Default, PartialEq, Eq)]
struct ProviderWords {
    status: Option<u16>,
    error_type: Option<String>,
    code: Option<String>,
    message: Option<String>,
    request_id: Option<String>,
}

impl ProviderWords {
    fn parse(message: &str) -> Self {
        let rest = message
            .strip_prefix("Model provider API error: ")
            .unwrap_or(message);
        let (status, body) = rest
            .split_once(" - ")
            .and_then(|(head, body)| Some((leading_status(head)?, body)))
            .map_or((None, rest), |(status, body)| (Some(status), body));
        let Some(json) = json_object(body) else {
            return Self {
                status,
                message: shortened(body),
                ..Self::default()
            };
        };
        let error = json.get("error").filter(|error| error.is_object());
        let field = |name: &str| error.and_then(|error| text(error.get(name)));
        Self {
            status,
            error_type: field("type").filter(|kind| kind != "error"),
            code: field("code")
                .or_else(|| error.and_then(|e| e.get("code")?.as_u64().map(|n| n.to_string()))),
            message: field("message")
                .or_else(|| text(json.get("error")))
                .or_else(|| text(json.get("message")))
                .or_else(|| text(json.get("detail")))
                .and_then(|words| shortened(&words)),
            request_id: text(json.get("request_id")).or_else(|| field("request_id")),
        }
    }
}

/// The 3-digit status `head` (`429 Too Many Requests`) starts with.
fn leading_status(head: &str) -> Option<u16> {
    let status = head.split_whitespace().next()?.parse::<u16>().ok()?;
    (100..=599).contains(&status).then_some(status)
}

/// The JSON object in `body`, which may carry words after it (a retry
/// hint the harness added).
fn json_object(body: &str) -> Option<Value> {
    let body = body.trim();
    let parsed = serde_json::from_str::<Value>(body).ok().or_else(|| {
        let (start, end) = (body.find('{')?, body.rfind('}')?);
        serde_json::from_str::<Value>(body.get(start..=end)?).ok()
    })?;
    parsed.is_object().then_some(parsed)
}

fn text(value: Option<&Value>) -> Option<String> {
    value?.as_str().map(str::to_string)
}

/// `words` on one line and at most [`MAX_PROVIDER_MESSAGE`] bytes long;
/// `None` when there are none.
fn shortened(words: &str) -> Option<String> {
    let line = words.split_whitespace().collect::<Vec<_>>().join(" ");
    (!line.is_empty()).then(|| crate::truncate_body(&line, MAX_PROVIDER_MESSAGE))
}

/// Whether `kind` reads as a provider's error type (`overloaded_error`).
fn is_error_type(kind: &str) -> bool {
    !kind.is_empty() && kind.chars().all(|c| c.is_ascii_lowercase() || c == '_')
}

#[cfg(test)]
mod tests;
