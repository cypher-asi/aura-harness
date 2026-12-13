//! zauth (zID) access tokens: what the harness signs in with and sends
//! as its bearer. The gateway passes the same token on to zpay to bill
//! the user, so it needs no key of its own there.
//!
//! zauth signs its access tokens with EdDSA (Ed25519) and publishes its
//! keys at `<ZAUTH_URL>/.well-known/jwks.json`. A token is taken on the
//! terms of [`crate::eddsa`]: a key id in that set, a good signature,
//! `iss` [`ZauthConfig::issuer`], `aud` naming [`ZauthConfig::audience`],
//! current, and a non-empty `sub` (the zID identity, the user billed).
//!
//! The gateway does not introspect: an access token lives 15 minutes,
//! and zpay asks zauth whether a session is still active when it bills.

use crate::eddsa::{EdDsaIssuer, IssuerSpec};
use crate::jwks::JwksTiming;
use crate::validate::TokenClaims;

/// The environment variable naming zauth's origin.
pub const ZAUTH_URL_ENV: &str = "ZAUTH_URL";
/// The environment variable naming the issuer zauth's tokens carry.
pub const ZAUTH_ISSUER_ENV: &str = "ZAUTH_ISSUER";
/// The environment variable naming the audience a zauth token must name.
pub const ZAUTH_AUDIENCE_ENV: &str = "ZAUTH_AUDIENCE";

/// zauth's origin, serving its key set, when [`ZAUTH_URL_ENV`] isn't set.
pub const DEFAULT_ZAUTH_URL: &str = "https://zauth.zero.tech";
/// The issuer zauth's tokens carry (zauth's `JWT_ISSUER`), when
/// [`ZAUTH_ISSUER_ENV`] isn't set.
pub const DEFAULT_ZAUTH_ISSUER: &str = "https://zauth.zero.tech";
/// The audience zauth's tokens name (zauth's `JWT_AUDIENCE`), when
/// [`ZAUTH_AUDIENCE_ENV`] isn't set. aura-api takes the same.
pub const DEFAULT_ZAUTH_AUDIENCE: &str = "zero-vault";

/// Where zauth is and what its tokens must say.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ZauthConfig {
    /// zauth's origin, such as `https://zauth.zero.tech`.
    pub url: String,
    /// The `iss` a token must carry.
    pub issuer: String,
    /// An audience the token's `aud` must name.
    pub audience: String,
}

impl Default for ZauthConfig {
    fn default() -> Self {
        Self {
            url: DEFAULT_ZAUTH_URL.to_string(),
            issuer: DEFAULT_ZAUTH_ISSUER.to_string(),
            audience: DEFAULT_ZAUTH_AUDIENCE.to_string(),
        }
    }
}

/// Checks zauth access tokens.
#[derive(Clone)]
pub(crate) struct ZauthTokens {
    issuer: EdDsaIssuer,
}

impl ZauthTokens {
    /// Tokens of the zauth `config` describes, its keys cached with `timing`.
    pub(crate) fn new(config: &ZauthConfig, timing: JwksTiming) -> Self {
        let url = config.url.trim_end_matches('/');
        let spec = IssuerSpec {
            name: "zauth",
            issuer: &config.issuer,
            audience: &config.audience,
            jwks_url: format!("{url}/.well-known/jwks.json"),
        };
        Self {
            issuer: EdDsaIssuer::new(spec, timing),
        }
    }

    /// The `iss` zauth's tokens carry.
    pub(crate) fn issuer(&self) -> &str {
        self.issuer.issuer()
    }

    /// The claims of `token`, whose header names key id `kid`, when it is
    /// a current zauth access token.
    pub(crate) async fn validate(
        &self,
        token: &str,
        kid: Option<&str>,
    ) -> Result<TokenClaims, String> {
        let sub = self.issuer.subject(token, kid).await?;
        // `id` stays empty so the billed user can only be `sub`.
        Ok(TokenClaims {
            id: None,
            sub: Some(sub),
        })
    }
}

#[cfg(test)]
mod tests;
