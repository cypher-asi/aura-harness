//! Which bearer tokens the gateway takes: zauth (ZID) access tokens and
//! aura-api's gateway tokens, both EdDSA and checked against their
//! issuer's published keys. The gateway holds no secret for either.
//!
//! Auth0 RS256 tokens and self-signed HS256 zOS tokens (the shared
//! cookie secret) are no longer taken: zauth is the access mechanism.

use jsonwebtoken::Algorithm;
use serde::Deserialize;

use crate::aura_api::{AuraApiTokens, DEFAULT_AURA_API_ORIGIN};
use crate::eddsa::unverified_issuer;
use crate::jwks::JwksTiming;
use crate::zauth::{ZauthConfig, ZauthTokens};

#[derive(Debug, Clone, Deserialize)]
pub struct TokenClaims {
    pub id: Option<String>,
    pub sub: Option<String>,
}

impl TokenClaims {
    pub fn user_id(&self) -> Option<&str> {
        self.id.as_deref().or(self.sub.as_deref())
    }
}

#[derive(Clone)]
pub struct TokenValidator {
    aura_api: AuraApiTokens,
    zauth: ZauthTokens,
}

impl Default for TokenValidator {
    fn default() -> Self {
        Self::new()
    }
}

impl TokenValidator {
    /// A validator taking zauth access tokens (zauth's production
    /// settings, [`ZauthConfig::default`]) and aura-api's gateway tokens
    /// from [`DEFAULT_AURA_API_ORIGIN`]. It needs no secret.
    pub fn new() -> Self {
        Self {
            aura_api: AuraApiTokens::new(DEFAULT_AURA_API_ORIGIN, JwksTiming::default()),
            zauth: ZauthTokens::new(&ZauthConfig::default(), JwksTiming::default()),
        }
    }

    /// Takes aura-api's gateway tokens from aura-api at `origin` instead
    /// of [`DEFAULT_AURA_API_ORIGIN`].
    #[must_use]
    pub fn with_aura_api_origin(mut self, origin: &str) -> Self {
        self.aura_api = AuraApiTokens::new(origin, JwksTiming::default());
        self
    }

    /// Takes zauth access tokens as `config` describes instead of
    /// zauth's production settings.
    #[must_use]
    pub fn with_zauth(mut self, config: &ZauthConfig) -> Self {
        self.zauth = ZauthTokens::new(config, JwksTiming::default());
        self
    }

    /// The claims of `token`: an EdDSA token, checked as a zauth access
    /// token when it claims zauth's issuer, else as an aura-api gateway
    /// token (either check verifies the issuer itself). Any other token
    /// is refused.
    pub async fn validate(&self, token: &str) -> Result<TokenClaims, String> {
        let header =
            jsonwebtoken::decode_header(token).map_err(|e| format!("Invalid token header: {e}"))?;
        if header.alg != Algorithm::EdDSA {
            return Err(format!(
                "Unsupported token algorithm {:?}: sign in with ZID (zauth)",
                header.alg
            ));
        }
        let kid = header.kid.as_deref();
        if unverified_issuer(token).as_deref() == Some(self.zauth.issuer()) {
            self.zauth.validate(token, kid).await
        } else {
            self.aura_api.validate(token, kid).await
        }
    }
}

#[cfg(test)]
mod tests;
