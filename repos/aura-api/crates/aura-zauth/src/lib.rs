//! # aura-zauth
//!
//! Checks a zauth (zID) access token, for every Aura service that lets a
//! signed-in user in: aura-api, and the cloud hub's door
//! (`repos/aura-harness/docs/aura-in-the-cloud.md` section 4). It depends
//! on no Aura crate, so the harness uses it by path as it does `aura-db`.
//!
//! [`ZauthIdentity`] checks a token in two steps:
//!
//! 1. **Locally.** The token must be an EdDSA JWT signed by one of
//!    zauth's published keys (`keys.rs`), with the configured issuer and
//!    audience, and current (`jwt.rs`). A forged, foreign or expired token
//!    stops here without a call.
//! 2. **With zauth.** `POST /v1/auth/introspect`, with the caller's own
//!    token as both the bearer and the body (zauth takes no client
//!    secret): only `active: true` for the same identity is accepted. This
//!    catches a session that was signed out or a device that was removed
//!    before the token's 15 minutes are up.
//!
//! [`Authenticator`] then keeps an accepted sign-in for a short while,
//! keyed by a SHA-256 fingerprint of the token, so a burst of requests
//! with one token introspects once.
//!
//! # Invariants
//!
//! - The token itself is never stored, logged or put in an error: the
//!   cache holds its fingerprint only.
//! - Only accepted sign-ins are cached; a refusal or a zauth failure is
//!   checked again next time.
//! - A cached sign-in is trusted for at most the configured TTL, so
//!   signing out takes effect within it. The token's own expiry is
//!   checked locally on every new check.
//! - Every call to zauth is bounded by [`ZauthConfig::timeout`] and
//!   follows no redirect.

mod cache;
mod jwt;
mod keys;
#[cfg(test)]
mod tests;

use async_trait::async_trait;
use cache::TokenCache;
use reqwest::StatusCode;
use serde::Deserialize;
use std::fmt;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

/// zauth's public origin.
pub const DEFAULT_ZAUTH_URL: &str = "https://zauth.zero.tech";
/// The issuer zauth's tokens carry.
pub const DEFAULT_ZAUTH_ISSUER: &str = "https://zauth.zero.tech";
/// The audience zauth's tokens name.
pub const DEFAULT_ZAUTH_AUDIENCE: &str = "zero-vault";

/// zauth, the zID sign-in service. None of it is secret: its keys are
/// public and introspection takes the caller's own token.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ZauthConfig {
    /// Its origin, `https://host[:port]`
    pub url: String,
    /// The `iss` a token must carry
    pub issuer: String,
    /// The audience a token must name
    pub audience: String,
    /// Longest a call to it takes
    pub timeout: Duration,
    /// How long its signing keys are kept before they are fetched again; a
    /// token with a key id not among them fetches them sooner
    pub jwks_cache: Duration,
}

impl Default for ZauthConfig {
    fn default() -> Self {
        Self {
            url: DEFAULT_ZAUTH_URL.to_string(),
            issuer: DEFAULT_ZAUTH_ISSUER.to_string(),
            audience: DEFAULT_ZAUTH_AUDIENCE.to_string(),
            timeout: Duration::from_secs(10),
            jwks_cache: Duration::from_secs(600),
        }
    }
}

/// The signed-in user: a ZID identity id, the `sub` of a zauth token.
/// (aura-db and the API still call it `zos_user_id`.)
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct ZosUserId(String);

impl ZosUserId {
    /// The id, if it isn't blank.
    #[must_use]
    pub fn new(id: impl Into<String>) -> Option<Self> {
        let id = id.into();
        (!id.trim().is_empty()).then_some(Self(id))
    }

    /// The id as text.
    #[must_use]
    pub fn as_str(&self) -> &str {
        &self.0
    }
}

impl fmt::Display for ZosUserId {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}

/// A checked sign-in: who, in which zID session, and since when.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SignIn {
    /// Who signed in.
    pub user: ZosUserId,
    /// The zID session the token belongs to, when it names one.
    pub session_id: Option<String>,
    /// When the user last proved who they are, in seconds since the Unix
    /// epoch: the token's `auth_time`, else its `iat`; `None` when it
    /// carries neither.
    pub authenticated_at: Option<u64>,
}

impl SignIn {
    /// A sign-in that says only who: no session, no time.
    #[must_use]
    pub const fn of(user: ZosUserId) -> Self {
        Self {
            user,
            session_id: None,
            authenticated_at: None,
        }
    }

    /// Whether the user proved who they are at most `within_secs` before
    /// `now` (seconds since the Unix epoch). A sign-in with no time is
    /// never fresh; one from up to [`FRESH_LEEWAY_SECS`] in the future
    /// (clock skew) is.
    #[must_use]
    pub fn is_fresh(&self, within_secs: u64, now: u64) -> bool {
        is_fresh(self.authenticated_at, within_secs, now)
    }
}

/// Whether a sign-in at `authenticated_at` is at most `within_secs` old at
/// `now`, as [`SignIn::is_fresh`] judges it.
#[must_use]
pub fn is_fresh(authenticated_at: Option<u64>, within_secs: u64, now: u64) -> bool {
    authenticated_at.is_some_and(|at| {
        at <= now.saturating_add(FRESH_LEEWAY_SECS) && now.saturating_sub(at) <= within_secs
    })
}

/// Clock skew allowed for a sign-in time ahead of ours.
pub const FRESH_LEEWAY_SECS: u64 = 60;

/// Why a caller wasn't let in.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum AuthError {
    /// The request has no `Authorization: Bearer` token.
    #[error("missing bearer token")]
    Missing,
    /// The token was refused: forged, expired, for another service, or
    /// its session signed out.
    #[error("the sign-in was refused")]
    Refused,
    /// zauth couldn't be asked, or gave an answer that isn't one.
    #[error("zauth could not check the sign-in: {0}")]
    Unavailable(String),
}

/// Something that turns a bearer token into the user it belongs to.
#[async_trait]
pub trait Identity: Send + Sync {
    /// The user `token` signs in as.
    async fn user(&self, token: &str) -> Result<ZosUserId, AuthError>;

    /// The sign-in `token` carries. The default knows only the user; an
    /// identity that reads the session and its time overrides it.
    async fn sign_in(&self, token: &str) -> Result<SignIn, AuthError> {
        self.user(token).await.map(SignIn::of)
    }
}

/// Checks bearer tokens with an [`Identity`], remembering accepted ones.
pub struct Authenticator {
    identity: Box<dyn Identity>,
    cache: TokenCache,
}

impl Authenticator {
    /// Check tokens with `identity`, trusting an accepted one for `ttl`.
    #[must_use]
    pub fn new(identity: Box<dyn Identity>, ttl: Duration) -> Self {
        Self {
            identity,
            cache: TokenCache::new(ttl),
        }
    }

    /// The user `token` signs in as.
    ///
    /// # Errors
    /// [`AuthError::Refused`] when the token is refused,
    /// [`AuthError::Unavailable`] when zauth can't say.
    pub async fn check(&self, token: &str) -> Result<ZosUserId, AuthError> {
        self.check_sign_in(token).await.map(|sign_in| sign_in.user)
    }

    /// The sign-in `token` carries: the user, the session and its time.
    ///
    /// # Errors
    /// As [`Self::check`].
    pub async fn check_sign_in(&self, token: &str) -> Result<SignIn, AuthError> {
        self.check_at(token, Instant::now()).await
    }

    async fn check_at(&self, token: &str, now: Instant) -> Result<SignIn, AuthError> {
        let fingerprint = cache::fingerprint(token);
        if let Some(sign_in) = self.cache.get(&fingerprint, now) {
            return Ok(sign_in);
        }
        let sign_in = self.identity.sign_in(token).await?;
        self.cache.insert(fingerprint, sign_in.clone(), now);
        Ok(sign_in)
    }
}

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
        self.sign_in(token).await.map(|sign_in| sign_in.user)
    }

    async fn sign_in(&self, token: &str) -> Result<SignIn, AuthError> {
        let parsed = jwt::parse(token)?;
        let key = self.keys.key(&parsed.kid).await?;
        let expected = jwt::Expected {
            issuer: &self.issuer,
            audience: &self.audience,
        };
        let verified = jwt::verify(&parsed, &key, &expected, unix_now())?;
        self.introspect(token, &verified.sub).await?;
        Ok(SignIn {
            user: ZosUserId::new(verified.sub).ok_or(AuthError::Refused)?,
            session_id: verified.session_id,
            authenticated_at: verified.authenticated_at,
        })
    }
}

/// Seconds since the Unix epoch; 0 for a clock set before it, which only
/// makes tokens look newer than they are (`nbf` still holds them back).
#[must_use]
pub fn unix_now() -> u64 {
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
