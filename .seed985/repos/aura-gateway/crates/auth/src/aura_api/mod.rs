//! Tokens aura-api issues for the gateway (`POST /v1/hub/gateway-token`,
//! step I7 of `repos/aura-harness/docs/cloud-isolation.md`).
//!
//! A cloud hub's member machines hold no ZID token. For each agent turn
//! the hub asks aura-api for a gateway-only token instead: an EdDSA JWT
//! signed with aura-api's key, published at its `/.well-known/jwks.json`.
//!
//! A token is taken only when all of these hold:
//! - its header names `EdDSA` and a key id in aura-api's key set;
//! - the signature verifies with that key;
//! - `iss` is aura-api's origin and `aud` is [`GATEWAY_AUDIENCE`]. aura-api
//!   signs its hub tokens with the same key, with its own origin as the
//!   audience, so the audience check is what keeps those out;
//! - `exp` hasn't passed (the library's 60 s leeway applies);
//! - `sub`, the user the gateway bills, is not empty.

use crate::eddsa::{EdDsaIssuer, IssuerSpec};
use crate::jwks::JwksTiming;
use crate::validate::TokenClaims;

/// The environment variable naming aura-api's origin.
pub const AURA_API_ORIGIN_ENV: &str = "AURA_API_ORIGIN";

/// aura-api's origin when [`AURA_API_ORIGIN_ENV`] isn't set.
pub const DEFAULT_AURA_API_ORIGIN: &str = "https://api.aura.ai";

/// The audience aura-api's gateway tokens name.
pub const GATEWAY_AUDIENCE: &str = "aura-gateway";

/// Checks tokens aura-api issued for the gateway.
#[derive(Clone)]
pub(crate) struct AuraApiTokens {
    issuer: EdDsaIssuer,
}

impl AuraApiTokens {
    /// Tokens issued by aura-api at `origin` (such as
    /// `https://api.aura.ai`), checked against its key set.
    pub(crate) fn new(origin: &str, timing: JwksTiming) -> Self {
        let origin = origin.trim_end_matches('/');
        let spec = IssuerSpec {
            name: "aura-api",
            issuer: origin,
            audience: GATEWAY_AUDIENCE,
            jwks_url: format!("{origin}/.well-known/jwks.json"),
        };
        Self {
            issuer: EdDsaIssuer::new(spec, timing),
        }
    }

    /// The claims of `token`, whose header names key id `kid`, when it is
    /// a current gateway token from aura-api.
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
