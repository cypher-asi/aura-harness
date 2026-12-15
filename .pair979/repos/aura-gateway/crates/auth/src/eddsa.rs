//! One issuer of EdDSA (Ed25519) tokens, checked against its published
//! key set: aura-api's gateway tokens and zauth's access tokens both go
//! through here.
//!
//! A token is taken only when all of these hold:
//! - its header names `EdDSA` and a key id in the issuer's key set;
//! - the signature verifies with that key;
//! - `iss` is the issuer and `aud` names the expected audience;
//! - `exp` hasn't passed and `nbf`, when present, has (the library's 60 s
//!   leeway applies to both);
//! - `sub`, the user the gateway bills, is not empty.

use jsonwebtoken::{decode, Algorithm, Validation};
use serde::Deserialize;

use crate::jwks::{JwksClient, JwksTiming, KeyKind};

/// The claims read from a token; the rest are checked by the validation
/// (`iss`, `aud`, `exp`, `nbf`) or not needed.
#[derive(Debug, Deserialize)]
struct SubjectClaims {
    sub: String,
}

/// The `iss` of a token, read before anything is checked.
#[derive(Debug, Deserialize)]
struct IssuerClaim {
    iss: Option<String>,
}

/// The `iss` a token claims, without checking its signature or anything
/// else. Only for choosing which issuer checks the token, which then
/// verifies `iss` itself.
pub(crate) fn unverified_issuer(token: &str) -> Option<String> {
    jsonwebtoken::dangerous::insecure_decode::<IssuerClaim>(token)
        .ok()?
        .claims
        .iss
}

/// What an [`EdDsaIssuer`] is: its name (for messages), the `iss` its
/// tokens carry, the audience they must name and where its keys are.
pub(crate) struct IssuerSpec<'a> {
    pub(crate) name: &'static str,
    pub(crate) issuer: &'a str,
    pub(crate) audience: &'a str,
    pub(crate) jwks_url: String,
}

/// Checks the EdDSA tokens of one issuer.
#[derive(Clone)]
pub(crate) struct EdDsaIssuer {
    name: &'static str,
    issuer: String,
    audience: String,
    jwks: JwksClient,
}

impl EdDsaIssuer {
    /// The issuer `spec` describes, its key set cached with `timing`.
    pub(crate) fn new(spec: IssuerSpec<'_>, timing: JwksTiming) -> Self {
        Self {
            name: spec.name,
            issuer: spec.issuer.to_string(),
            audience: spec.audience.to_string(),
            jwks: JwksClient::new(spec.jwks_url, KeyKind::Ed25519, timing),
        }
    }

    /// The `iss` this issuer's tokens carry.
    pub(crate) fn issuer(&self) -> &str {
        &self.issuer
    }

    /// The subject of `token`, whose header names key id `kid`, when it
    /// is a current token of this issuer for the expected audience.
    pub(crate) async fn subject(&self, token: &str, kid: Option<&str>) -> Result<String, String> {
        let name = self.name;
        let kid = kid.ok_or_else(|| format!("{name} token has no key id"))?;
        let key = self.jwks.get_key(kid).await?;

        let mut validation = Validation::new(Algorithm::EdDSA);
        validation.set_audience(&[&self.audience]);
        validation.set_issuer(&[&self.issuer]);
        validation.set_required_spec_claims(&["exp", "iss", "aud", "sub"]);
        validation.validate_nbf = true;

        let claims = decode::<SubjectClaims>(token, &key, &validation)
            .map_err(|e| format!("{name} token validation failed: {e}"))?
            .claims;
        if claims.sub.trim().is_empty() {
            return Err(format!("{name} token has an empty subject"));
        }
        Ok(claims.sub)
    }
}
