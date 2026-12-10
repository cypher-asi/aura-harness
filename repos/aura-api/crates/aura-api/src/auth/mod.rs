//! Who is calling: the caller's ZID sign-in, a zauth access token.
//!
//! aura-api holds no secret for it. [`ZauthIdentity`] checks a request's
//! bearer token itself against zauth's published keys, then asks zauth's
//! `POST /v1/auth/introspect` whether the session is still live, and
//! answers with the ZID identity id (the token's `sub`). [`Authenticator`]
//! keeps an accepted answer for a short while, keyed by a SHA-256
//! fingerprint of the token, so a burst of requests introspects once.
//!
//! # Invariants
//!
//! - The token itself is never stored, logged or put in an error: the
//!   cache holds its fingerprint only.
//! - Only accepted sign-ins are cached; a refusal or a zauth failure is
//!   checked again next time.
//! - A cached sign-in is trusted for at most the configured TTL (capped at
//!   five minutes by the config), so signing out takes effect within it.
//!   The token's own expiry is checked locally on every new check.

mod cache;
#[cfg(test)]
mod tests;
mod zauth;

pub use zauth::ZauthIdentity;

use async_trait::async_trait;
use axum::extract::{FromRef, FromRequestParts};
use axum::http::{header, request::Parts};
use cache::TokenCache;
use std::fmt;
use std::sync::Arc;
use std::time::{Duration, Instant};

use crate::error::ApiError;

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
        self.check_at(token, Instant::now()).await
    }

    async fn check_at(&self, token: &str, now: Instant) -> Result<ZosUserId, AuthError> {
        let fingerprint = cache::fingerprint(token);
        if let Some(user) = self.cache.get(&fingerprint, now) {
            return Ok(user);
        }
        let user = self.identity.user(token).await?;
        self.cache.insert(fingerprint, user.clone(), now);
        Ok(user)
    }
}

/// The signed-in caller of a request: extract it to require a sign-in.
#[derive(Debug, Clone)]
pub struct Caller {
    /// Who signed in.
    pub user: ZosUserId,
}

impl<S> FromRequestParts<S> for Caller
where
    S: Send + Sync,
    Arc<Authenticator>: FromRef<S>,
{
    type Rejection = ApiError;

    async fn from_request_parts(parts: &mut Parts, state: &S) -> Result<Self, Self::Rejection> {
        let token = bearer(parts).ok_or(AuthError::Missing)?;
        let authenticator = Arc::<Authenticator>::from_ref(state);
        let user = authenticator.check(token).await?;
        Ok(Self { user })
    }
}

/// The request's bearer token, if it has a non-empty one.
fn bearer(parts: &Parts) -> Option<&str> {
    parts
        .headers
        .get(header::AUTHORIZATION)?
        .to_str()
        .ok()?
        .strip_prefix("Bearer ")
        .map(str::trim)
        .filter(|token| !token.is_empty())
}
