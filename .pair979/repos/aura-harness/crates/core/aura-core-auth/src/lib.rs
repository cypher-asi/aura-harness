//! # aura-core-auth
//!
//! Layer: core
//!
//! Pure auth primitive types and provider traits only — no network, no
//! storage, no provider implementations. Each auth method lives in its
//! own surface-layer crate (`aura-auth-zid`, `aura-auth-chatgpt`,
//! `aura-auth-claude`) implementing the traits below; `aura-auth`
//! composes them with credential storage.
//!
//! ## Invariants
//!
//! - [`ZidSession`] never shows its tokens in `Debug`.
//! - [`AccessToken`] / [`RefreshToken`] are opaque strings; the crate
//!   has no opinion on format (JWT vs. opaque) — that lives in the
//!   provider implementation.
//! - The model layer depends on [`CredentialResolver`] only, never on
//!   a concrete auth backend.
//!
//! ## Failure modes
//!
//! - [`AuthError`] is a closed taxonomy of primitive failure modes
//!   that any auth backend can produce without dragging in
//!   network/keyring dependencies. Backends layer richer error
//!   variants on top via `#[from]`.

#![forbid(unsafe_code)]

mod codex_version;
mod named;
mod oauth;
mod provider;
mod session;
mod traits;

use serde::{Deserialize, Serialize};

pub use aura_core_types::UserId;
pub use codex_version::{codex_client_version, CODEX_CLIENT_VERSION, CODEX_CLIENT_VERSION_ENV};
pub use named::{accounts_named, name_accounts};
pub use oauth::{
    token_tail, AuthorizationRequest, CallbackParams, DeviceLogin, InferenceCredential, LinkGrant,
    LinkStatus, LinkedAccount, LoopbackRedirect, OAuthTokens, PlanAccount, RedirectStrategy,
    TOKEN_TAIL_CHARS,
};
pub use provider::{Owner, ProviderKind, UnknownProvider, CHATGPT_ACCOUNT_HEADER};
pub use session::ZidSession;
pub use traits::{CredentialResolver, IdentityProvider, SubscriptionProvider};

/// Errors produced by pure auth primitives.
///
/// Network/keyring/io variants live on top of this in backend crates
/// via `#[from]` or wrapping.
#[derive(Debug, thiserror::Error)]
pub enum AuthError {
    /// Serialisation/deserialisation of credential data failed.
    #[error("credential serialization error: {0}")]
    Serialization(#[from] serde_json::Error),
    /// Backend returned a structured rejection from the upstream auth
    /// provider.
    #[error("auth provider rejected the request (status {status}): {message}")]
    Rejected {
        /// HTTP-style status code returned by the provider.
        status: u16,
        /// Provider-specific error code.
        code: String,
        /// Human-readable message.
        message: String,
    },
    /// The provider returned a response that did not match the
    /// expected shape.
    #[error("malformed auth response: {0}")]
    Malformed(String),
    /// Local storage backend reported an unrecoverable error.
    #[error("auth storage error: {0}")]
    Storage(String),
    /// No account for this provider is linked to the active identity.
    #[error("no {0} account is linked; run `aura login {id}`", id = .0.id())]
    NotLinked(ProviderKind),
    /// Stored credentials were revoked or expired; the user must sign in again.
    #[error("{0}")]
    ReauthRequired(String),
    /// The provider is temporarily unreachable; stored credentials are kept.
    #[error("{0}")]
    Unavailable(String),
    /// The user declined or abandoned the sign-in.
    #[error("{0}")]
    Declined(String),
    /// A callback, state or argument failed validation.
    #[error("{0}")]
    Invalid(String),
}

/// An opaque access token issued by the upstream auth provider.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct AccessToken(pub String);

impl AccessToken {
    /// Return the inner string slice.
    #[must_use]
    pub fn as_str(&self) -> &str {
        &self.0
    }
}

/// A refresh token, when issued by the provider.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct RefreshToken(pub String);

impl RefreshToken {
    /// Return the inner string slice.
    #[must_use]
    pub fn as_str(&self) -> &str {
        &self.0
    }
}

/// Either kind of token, tagged by kind on the wire.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum Token {
    /// An access token.
    Access {
        /// Raw token value.
        value: String,
    },
    /// A refresh token.
    Refresh {
        /// Raw token value.
        value: String,
    },
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn token_tagged_kind_serialisation() {
        let t = Token::Access { value: "x".into() };
        let json = serde_json::to_value(&t).unwrap();
        assert_eq!(json["kind"], "access");
        assert_eq!(json["value"], "x");
    }

    #[test]
    fn not_linked_names_the_login_command() {
        let message = AuthError::NotLinked(ProviderKind::Chatgpt).to_string();
        assert!(message.contains("aura login chatgpt"), "{message}");
    }
}
