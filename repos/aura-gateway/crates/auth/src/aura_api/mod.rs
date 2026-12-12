//! Tokens aura-api issues for the gateway (`POST /v1/hub/gateway-token`,
//! step I7 of `repos/aura-harness/docs/cloud-isolation.md`).
//!
//! A cloud hub's member machines hold no zID token. For each agent turn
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

use jsonwebtoken::{decode, Algorithm, Validation};
use serde::Deserialize;

use crate::jwks::{JwksClient, JwksTiming, KeyKind};
use crate::validate::TokenClaims;

/// The environment variable naming aura-api's origin.
pub const AURA_API_ORIGIN_ENV: &str = "AURA_API_ORIGIN";

/// aura-api's origin when [`AURA_API_ORIGIN_ENV`] isn't set.
pub const DEFAULT_AURA_API_ORIGIN: &str = "https://api.aura.ai";

/// The audience aura-api's gateway tokens name.
pub const GATEWAY_AUDIENCE: &str = "aura-gateway";

/// The claims read from a gateway token; the rest are checked by the
/// validation (`iss`, `aud`, `exp`) or not needed.
#[derive(Debug, Deserialize)]
struct GatewayClaims {
    sub: String,
}

/// Checks tokens aura-api issued for the gateway.
#[derive(Clone)]
pub(crate) struct AuraApiTokens {
    issuer: String,
    jwks: JwksClient,
}

impl AuraApiTokens {
    /// Tokens issued by aura-api at `origin` (such as
    /// `https://api.aura.ai`), checked against its key set.
    pub(crate) fn new(origin: &str, timing: JwksTiming) -> Self {
        let issuer = origin.trim_end_matches('/').to_string();
        let jwks = JwksClient::new(
            format!("{issuer}/.well-known/jwks.json"),
            KeyKind::Ed25519,
            timing,
        );
        Self { issuer, jwks }
    }

    /// The claims of `token`, whose header names key id `kid`, when it is
    /// a current gateway token from aura-api.
    pub(crate) async fn validate(
        &self,
        token: &str,
        kid: Option<&str>,
    ) -> Result<TokenClaims, String> {
        let kid = kid.ok_or("EdDSA token has no key id")?;
        let key = self.jwks.get_key(kid).await?;

        let mut validation = Validation::new(Algorithm::EdDSA);
        validation.set_audience(&[GATEWAY_AUDIENCE]);
        validation.set_issuer(&[&self.issuer]);
        validation.set_required_spec_claims(&["exp", "iss", "aud", "sub"]);

        let claims = decode::<GatewayClaims>(token, &key, &validation)
            .map_err(|e| format!("aura-api token validation failed: {e}"))?
            .claims;
        if claims.sub.trim().is_empty() {
            return Err("aura-api token has an empty subject".to_string());
        }
        // `id` stays empty so the billed user can only be `sub`.
        Ok(TokenClaims {
            id: None,
            sub: Some(claims.sub),
        })
    }
}

#[cfg(test)]
mod tests;
