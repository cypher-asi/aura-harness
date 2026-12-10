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

pub use aura_zauth::{AuthError, Authenticator, Identity, ZauthIdentity, ZosUserId};

use axum::extract::{FromRef, FromRequestParts};
use axum::http::{header, request::Parts};
use std::sync::Arc;

use crate::error::ApiError;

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
