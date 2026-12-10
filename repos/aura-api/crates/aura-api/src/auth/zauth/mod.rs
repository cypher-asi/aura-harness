//! [`ZauthIdentity`]: checks a zauth (ZID) access token in two steps.
//!
//! 1. **Locally.** The token must be an EdDSA JWT signed by one of
//!    zauth's published keys ([`keys`]), with the configured issuer and
//!    audience, and current ([`jwt`]). A forged, foreign or expired token
//!    stops here without a call.
//! 2. **With zauth.** `POST /v1/auth/introspect`, with the caller's own
//!    token as both the bearer and the body (zauth takes no client
//!    secret): only `active: true` for the same identity is accepted. This
//!    catches a session that was signed out or a device that was removed
//!    before the token's 15 minutes are up.
//!
//! [`super::Authenticator`] then keeps an accepted sign-in for its TTL, so
//! a burst of requests with one token introspects once.

mod jwt;
mod keys;

use super::{AuthError, Identity, ZosUserId};
use crate::config::ZauthConfig;
use async_trait::async_trait;
use reqwest::StatusCode;
use serde::Deserialize;
use std::time::{SystemTime, UNIX_EPOCH};

/// The zauth route that says whether a token is still live.
const INTROSPECT_PATH: &str = "/v1/auth/introspect";

/// What introspection answers; the rest of its fields aren't needed.
#[derive(Deserialize)]
struct Introspection {
    active: bool,
    identity_id: Option<String>,
}

/// zauth, as the judge of sign-ins.
pub struct ZauthIdentity {
    http: reqwest::Client,
    introspect_url: String,
    issuer: String,
    audience: String,
    keys: keys::KeySet,
}

impl ZauthIdentity {
    /// A client for zauth as `config` sets it, every call bounded by its
    /// timeout. Redirects are not followed, so a token only ever goes to
    /// the configured origin.
    ///
    /// # Errors
    /// When the HTTP client can't be built (no TLS roots).
    pub fn new(config: &ZauthConfig) -> Result<Self, reqwest::Error> {
        let http = reqwest::Client::builder()
            .timeout(config.timeout)
            .connect_timeout(config.timeout)
            .redirect(reqwest::redirect::Policy::none())
            .user_agent(concat!("aura-api/", env!("CARGO_PKG_VERSION")))
            .build()?;
        Ok(Self {
            keys: keys::KeySet::new(http.clone(), &config.url, config.jwks_cache),
            introspect_url: format!("{}{INTROSPECT_PATH}", config.url),
            issuer: config.issuer.clone(),
            audience: config.audience.clone(),
            http,
        })
    }

    /// Whether zauth says `token` is live and belongs to `user`.
    async fn introspect(&self, token: &str, user: &str) -> Result<(), AuthError> {
        let response = self
            .http
            .post(&self.introspect_url)
            .bearer_auth(token)
            .json(&serde_json::json!({ "token": token }))
            .send()
            .await
            .map_err(|e| unavailable("introspecting", &e))?;
        match response.status() {
            StatusCode::OK => {}
            StatusCode::UNAUTHORIZED | StatusCode::FORBIDDEN => return Err(AuthError::Refused),
            status => {
                return Err(AuthError::Unavailable(format!(
                    "{INTROSPECT_PATH} answered {status}"
                )))
            }
        }
        let answer: Introspection = response.json().await.map_err(|_| {
            AuthError::Unavailable(format!("{INTROSPECT_PATH} sent no introspection"))
        })?;
        if answer.active && answer.identity_id.as_deref() == Some(user) {
            Ok(())
        } else {
            Err(AuthError::Refused)
        }
    }
}

#[async_trait]
impl Identity for ZauthIdentity {
    async fn user(&self, token: &str) -> Result<ZosUserId, AuthError> {
        let parsed = jwt::parse(token)?;
        let key = self.keys.key(&parsed.kid).await?;
        let expected = jwt::Expected {
            issuer: &self.issuer,
            audience: &self.audience,
        };
        let user = jwt::verify(&parsed, &key, &expected, unix_now())?;
        self.introspect(token, &user).await?;
        ZosUserId::new(user).ok_or(AuthError::Refused)
    }
}

/// Seconds since the Unix epoch; 0 for a clock set before it, which only
/// makes tokens look newer than they are (`nbf` still holds them back).
fn unix_now() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |since| since.as_secs())
}

/// A transport failure while `doing` something, described without the
/// request (which carries the token).
fn unavailable(doing: &str, error: &reqwest::Error) -> AuthError {
    let why = if error.is_timeout() {
        "timed out"
    } else if error.is_connect() {
        "could not connect"
    } else {
        "request failed"
    };
    AuthError::Unavailable(format!("{doing}: {why}"))
}
