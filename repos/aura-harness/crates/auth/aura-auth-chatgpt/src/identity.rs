//! id_token verification against the issuer's JWKS.

use aura_core_auth::AuthError;
use base64::Engine;
use jsonwebtoken::jwk::JwkSet;
use jsonwebtoken::{decode, decode_header, Algorithm, DecodingKey, Validation};
use serde::Deserialize;
use serde_json::Value;

#[derive(Clone, Deserialize)]
pub(crate) struct Claims {
    pub sub: String,
    #[serde(default)]
    pub nonce: String,
    #[serde(default)]
    pub azp: Option<String>,
    pub aud: Value,
    #[serde(default)]
    pub email: String,
}

fn invalid() -> AuthError {
    AuthError::Invalid("ChatGPT identity could not be verified".into())
}

/// Verify `token`'s signature, issuer, audience and (when given) nonce.
pub(crate) fn verify(
    token: &str,
    keys: &JwkSet,
    issuer: &str,
    client: &str,
    nonce: Option<&str>,
) -> Result<Claims, AuthError> {
    let header = decode_header(token).map_err(|_| invalid())?;
    if ![Algorithm::RS256, Algorithm::ES256].contains(&header.alg) {
        return Err(invalid());
    }
    let key = keys
        .find(header.kid.as_deref().ok_or_else(invalid)?)
        .ok_or_else(invalid)?;
    let mut validation = Validation::new(header.alg);
    validation.set_required_spec_claims(&["iss", "aud", "exp", "sub"]);
    validation.set_audience(&[client]);
    validation.set_issuer(&[issuer]);
    validation.leeway = 0;
    validation.validate_nbf = true;
    let claims = decode::<Claims>(
        token,
        &DecodingKey::from_jwk(key).map_err(|_| invalid())?,
        &validation,
    )
    .map_err(|_| invalid())?
    .claims;
    let multi_audience = claims.aud.as_array().is_some_and(|a| a.len() > 1);
    // Codex's authorize endpoint does not echo a nonce. A token that
    // carries one must match; a token without one is still accepted.
    if nonce.is_some_and(|n| !claims.nonce.is_empty() && n != claims.nonce)
        || claims.sub.is_empty()
        || claims.azp.as_ref().is_some_and(|a| a != client)
        || (multi_audience && claims.azp.as_deref() != Some(client))
    {
        return Err(invalid());
    }
    Ok(claims)
}

fn payload(id_token: &str) -> Option<Value> {
    let segment = id_token.split('.').nth(1)?;
    let bytes = base64::engine::general_purpose::URL_SAFE_NO_PAD
        .decode(segment.trim_end_matches('='))
        .ok()?;
    serde_json::from_slice(&bytes).ok()
}

fn claim_str(claims: &Value, key: &str) -> Option<String> {
    claims[key]
        .as_str()
        .filter(|s| !s.is_empty())
        .map(str::to_owned)
}

/// `chatgpt_plan_type` (e.g. `plus`, `pro`) from an id_token. The
/// signature is not checked: only pass tokens [`verify`] already accepted.
pub(crate) fn plan_type(id_token: &str) -> Option<String> {
    let claims = payload(id_token)?;
    claim_str(&claims[crate::AUTH_CLAIM], "chatgpt_plan_type")
}

/// `chatgpt_account_id` from an id_token, at the top level or under
/// [`crate::AUTH_CLAIM`]. The signature is not checked: only pass tokens
/// [`verify`] already accepted.
pub(crate) fn account_id(id_token: &str) -> Option<String> {
    let claims = payload(id_token)?;
    claim_str(&claims, "chatgpt_account_id")
        .or_else(|| claim_str(&claims[crate::AUTH_CLAIM], "chatgpt_account_id"))
}
