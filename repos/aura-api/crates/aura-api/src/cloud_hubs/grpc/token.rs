//! Signing in to boxd: the API key is exchanged at the console's
//! `POST /api/v1/auth/token` for a JWT that lives one hour, cached until
//! [`REFRESH_BEFORE`] its expiry. As the harness's `token::TokenSource`.
//!
//! Neither the key nor the token is logged or put in an error: an error
//! names the exchange URL and the HTTP status at most.

use std::time::{Duration, SystemTime, UNIX_EPOCH};

use serde::Deserialize;
use tokio::sync::Mutex;

use super::CONNECT_TIMEOUT;
use crate::cloud_hubs::boxd::{BoxdError, CALL_TIMEOUT};
use crate::config::Secret;

/// Refresh a cached token this long before it expires.
const REFRESH_BEFORE: Duration = Duration::from_secs(5 * 60);

const OP: &str = "token exchange";

/// The exchange's answer.
#[derive(Deserialize)]
struct ExchangeAnswer {
    token: String,
    /// Unix seconds.
    expires_at: u64,
}

struct Cached {
    token: Secret,
    expires_at: u64,
}

/// Hands out a bearer token for one key's boxd calls.
pub(super) struct TokenSource {
    key: Secret,
    exchange_url: String,
    http: reqwest::Client,
    cached: Mutex<Option<Cached>>,
}

impl std::fmt::Debug for TokenSource {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("TokenSource")
            .field("exchange_url", &self.exchange_url)
            .finish_non_exhaustive()
    }
}

fn now_secs() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |since| since.as_secs())
}

/// The HTTP client exchanges go through, bounded by [`CALL_TIMEOUT`].
pub(super) fn http_client() -> Result<reqwest::Client, BoxdError> {
    reqwest::Client::builder()
        .timeout(CALL_TIMEOUT)
        .connect_timeout(CONNECT_TIMEOUT)
        .build()
        .map_err(|err| BoxdError::Failed {
            op: OP,
            why: format!("no HTTP client: {err}"),
        })
}

impl TokenSource {
    /// A source exchanging `key` at `exchange_url` through `http`.
    pub(super) fn new(key: Secret, exchange_url: String, http: reqwest::Client) -> Self {
        Self {
            key,
            exchange_url,
            http,
            cached: Mutex::new(None),
        }
    }

    /// A hint for diagnostics only, never used for authorization. Do not
    /// expose even the prefix outside the credential boundary.
    pub(super) fn key_kind(&self, keys: &[super::proto::ApiKeyInfo]) -> &'static str {
        let mut matches = keys
            .iter()
            .filter(|k| !k.key_prefix.is_empty() && self.key.expose().starts_with(&k.key_prefix));
        match (matches.next().map(|key| key.kind.as_str()), matches.next()) {
            (Some("org"), None) => "org",
            (Some("member"), None) => "member",
            _ => "unknown",
        }
    }

    /// A token valid for at least [`REFRESH_BEFORE`] more.
    pub(super) async fn bearer(&self) -> Result<Secret, BoxdError> {
        let mut cached = self.cached.lock().await;
        let fresh_until = now_secs() + REFRESH_BEFORE.as_secs();
        if let Some(entry) = cached.as_ref().filter(|c| c.expires_at > fresh_until) {
            return Ok(entry.token.clone());
        }
        let answer = self.exchange().await?;
        let token = Secret::new(answer.token);
        *cached = Some(Cached {
            token: token.clone(),
            expires_at: answer.expires_at,
        });
        Ok(token)
    }

    /// Forget the cached token, after boxd answered `UNAUTHENTICATED`.
    pub(super) async fn invalidate(&self) {
        *self.cached.lock().await = None;
    }

    async fn exchange(&self) -> Result<ExchangeAnswer, BoxdError> {
        let body = serde_json::json!({ "api_key": self.key.expose() });
        let response = self
            .http
            .post(&self.exchange_url)
            .json(&body)
            .send()
            .await
            // reqwest's error names the URL, never the body.
            .map_err(|err| BoxdError::Unavailable {
                op: OP,
                why: format!("{}: {err}", self.exchange_url),
            })?;
        let status = response.status();
        if !status.is_success() {
            // The body may echo the request; keep only the status.
            let why = format!("{} answered {status}", self.exchange_url);
            return Err(if status.is_server_error() || status.as_u16() == 429 {
                BoxdError::Unavailable { op: OP, why }
            } else {
                BoxdError::Failed { op: OP, why }
            });
        }
        response
            .json::<ExchangeAnswer>()
            .await
            .map_err(|_| BoxdError::Failed {
                op: OP,
                why: format!("{} gave an unreadable answer", self.exchange_url),
            })
    }
}
