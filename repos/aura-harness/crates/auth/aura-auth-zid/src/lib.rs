//! # aura-auth-zid
//!
//! Layer: auth
//!
//! zID identity provider: Aura's one sign-in. [`ZidClient`] signs in to
//! zauth (`https://zauth.zero.tech`) with an email and password through
//! OPAQUE, so the password never leaves this computer, renews the
//! session's tokens and revokes it at sign-out. [`ZidIdentity`] adapts it
//! to [`aura_core_auth::IdentityProvider`].
//!
//! ## Invariants
//!
//! - The OPAQUE suite is zauth's own ([`opaque::ZauthOpaque`]): any other
//!   fails every sign-in.
//! - No token, password or response body reaches a log or an error;
//!   zauth's messages are redacted and cut short.
//! - Every call is bounded ([`aura_auth_kit::http::REQUEST_TIMEOUT`]) and
//!   follows no redirect.
//!
//! ## Failure modes
//!
//! - Wrong credentials: [`aura_core_auth::AuthError::Rejected`] with
//!   status 401.
//! - A session zauth no longer has (revoked, expired, or its refresh token
//!   spent twice): [`aura_core_auth::AuthError::ReauthRequired`] from
//!   [`ZidClient::refresh`].
//! - zauth unreachable or failing: [`aura_core_auth::AuthError::Unavailable`].

#![forbid(unsafe_code)]

mod client;
mod opaque;
mod token;
mod wire;

pub use client::{ZidClient, ZAUTH_URL};
pub use opaque::ZauthOpaque;

use async_trait::async_trait;
use aura_core_auth::{AuthError, IdentityProvider, ProviderKind, ZidSession};
use chrono::Utc;
use tracing::debug;

/// Renew a session before revoking it when its access token has less
/// than this left: zauth revokes only with a live token.
const REVOKE_MARGIN_SECS: i64 = 30;

/// [`IdentityProvider`] backed by [`ZidClient`].
pub struct ZidIdentity {
    client: ZidClient,
}

impl ZidIdentity {
    /// The provider over zauth at [`ZAUTH_URL`].
    ///
    /// # Errors
    ///
    /// [`AuthError::Unavailable`] when the HTTP client can't be built.
    pub fn new() -> Result<Self, AuthError> {
        Ok(Self {
            client: ZidClient::new()?,
        })
    }

    /// The provider over `client`.
    #[must_use]
    pub fn with_client(client: ZidClient) -> Self {
        Self { client }
    }

    /// The underlying client.
    #[must_use]
    pub fn client(&self) -> &ZidClient {
        &self.client
    }
}

#[async_trait]
impl IdentityProvider for ZidIdentity {
    fn kind(&self) -> ProviderKind {
        ProviderKind::Zid
    }

    async fn login(&self, email: &str, password: &str) -> Result<ZidSession, AuthError> {
        self.client.login(email, password).await
    }

    async fn refresh(&self, session: &ZidSession) -> Result<ZidSession, AuthError> {
        self.client.refresh(session).await
    }

    async fn logout(&self, session: &ZidSession) {
        let renewed;
        let live = if session.expires_within(Utc::now(), REVOKE_MARGIN_SECS) {
            match self.client.refresh(session).await {
                Ok(fresh) => {
                    renewed = fresh;
                    &renewed
                }
                // A session that can't be renewed is over or unreachable;
                // the local copy is cleared either way.
                Err(error) => {
                    debug!(%error, "zID session not renewed for sign-out");
                    return;
                }
            }
        } else {
            session
        };
        if let Err(error) = self.client.revoke(live).await {
            debug!(%error, "zID sign-out request failed (best-effort)");
        }
    }
}
