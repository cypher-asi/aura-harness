//! Who is calling: the caller's ZID sign-in, a zauth access token.
//!
//! aura-api holds no secret for it. The check itself is the shared
//! `aura-zauth` crate's ([`ZauthIdentity`], [`Authenticator`]): a
//! request's bearer token is checked against zauth's published keys, then
//! zauth's introspection, and an accepted answer is kept for a short
//! while by the token's fingerprint. This module turns a request into its
//! [`Caller`].

#[cfg(test)]
mod tests;

pub use aura_zauth::{AuthError, Authenticator, Identity, SignIn, ZauthIdentity, ZosUserId};

use axum::extract::{FromRef, FromRequestParts};
use axum::http::{header, request::Parts};
use std::sync::Arc;

use crate::error::ApiError;

/// How recent a sign-in must be for what can take over or retire a live
/// hub, and for making a hub grant: 10 minutes.
pub const FRESH_SIGN_IN_SECS: u64 = 10 * 60;

/// The signed-in caller of a request: extract it to require a sign-in.
#[derive(Debug, Clone)]
pub struct Caller {
    /// Who signed in.
    pub user: ZosUserId,
    /// The zID session of the caller's token, when it names one.
    pub session_id: Option<String>,
    /// When the caller last proved who they are (seconds since the Unix
    /// epoch), when the token says.
    pub authenticated_at: Option<u64>,
}

impl Caller {
    /// Whether the caller signed in at most [`FRESH_SIGN_IN_SECS`] ago.
    #[must_use]
    pub fn is_fresh(&self) -> bool {
        self.is_fresh_at(aura_zauth::unix_now())
    }

    /// [`Self::is_fresh`] at `now` (seconds since the Unix epoch).
    #[must_use]
    pub fn is_fresh_at(&self, now: u64) -> bool {
        aura_zauth::is_fresh(self.authenticated_at, FRESH_SIGN_IN_SECS, now)
    }
}

impl From<SignIn> for Caller {
    fn from(sign_in: SignIn) -> Self {
        Self {
            user: sign_in.user,
            session_id: sign_in.session_id,
            authenticated_at: sign_in.authenticated_at,
        }
    }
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
        Ok(authenticator.check_sign_in(token).await?.into())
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
