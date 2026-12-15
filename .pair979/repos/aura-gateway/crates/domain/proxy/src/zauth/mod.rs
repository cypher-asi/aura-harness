//! The gateway's own zauth sign-in, used to call zpay.
//!
//! zpay lets a service in only with a zauth access token for the `zpay`
//! audience whose subject is the service's own zauth identity
//! (aura-gateway's is registered in zauth's `SERVICE_CLIENTS`). zauth has
//! no OAuth `client_credentials` grant for this: its machine keys are zid
//! ML-DSA-87 keys, which JOSE can't express. The gateway proves who it is
//! with its machine key instead:
//!
//! 1. `GET {ZAUTH_URL}/v1/auth/challenge?machine_id=<uuid>` returns a
//!    challenge (base64 of a zid `Challenge` as JSON).
//! 2. The gateway signs the challenge's canonical 130-byte form with its
//!    machine key under the signing context
//!    `(Machine, "zauth-machine-challenge")` ([`challenge`]).
//! 3. `POST {ZAUTH_URL}/v1/auth/login/machine` with the hex signature and
//!    `audience: "zpay"` returns an access token (at most 900 s) and a
//!    refresh token for the session.
//!
//! [`ServiceToken`] keeps one token in memory, renews it about 60 s before
//! it expires (`POST /v1/auth/refresh` first, a new challenge sign-in if
//! that fails) and never hands out a token with 30 s or less left. Tokens
//! and the machine key are never logged.

mod challenge;
mod session;
mod token;

#[cfg(test)]
mod tests;

pub use challenge::{
    canonicalize_challenge, machine_challenge_context, Challenge, ChallengeSigner, EntityType,
    ZidMachineSigner,
};
pub use token::ServiceToken;

use uuid::Uuid;

/// The audience zpay requires in a service token's `aud`.
pub const ZPAY_AUDIENCE: &str = "zpay";
/// zauth's challenge endpoint.
pub const CHALLENGE_PATH: &str = "/v1/auth/challenge";
/// zauth's machine-key sign-in endpoint.
pub const LOGIN_PATH: &str = "/v1/auth/login/machine";
/// zauth's session refresh endpoint.
pub const REFRESH_PATH: &str = "/v1/auth/refresh";

/// Renew a cached token once it has this many seconds or less left.
pub const RENEW_BEFORE_EXPIRY_SECS: i64 = 60;
/// Never send a token with this many seconds or less left.
pub const MIN_REMAINING_SECS: i64 = 30;

/// A failed zauth sign-in, refresh or signature. The message never holds
/// a token or the machine key.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
#[error("{0}")]
pub struct ZauthError(pub String);

fn err(message: impl Into<String>) -> ZauthError {
    ZauthError(message.into())
}

/// Where and as which machine the gateway signs in to zauth.
#[derive(Debug, Clone)]
pub struct ZauthSignIn {
    /// zauth's origin, such as `https://zauth.zero.tech` (`ZAUTH_URL`).
    pub base_url: String,
    /// The enrolled machine whose key signs the challenge
    /// (`ZAUTH_MACHINE_ID`).
    pub machine_id: Uuid,
    /// The audience asked for and required in the token; [`ZPAY_AUDIENCE`].
    pub audience: String,
}

impl ZauthSignIn {
    /// Sign in at `base_url` as `machine_id`, for zpay's audience.
    pub fn new(base_url: impl Into<String>, machine_id: Uuid) -> Self {
        Self {
            base_url: base_url.into(),
            machine_id,
            audience: ZPAY_AUDIENCE.to_string(),
        }
    }

    fn url(&self, path: &str) -> String {
        format!("{}{path}", self.base_url.trim_end_matches('/'))
    }
}
