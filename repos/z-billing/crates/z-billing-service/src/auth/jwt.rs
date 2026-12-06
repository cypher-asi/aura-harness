//! JWT validation: RS256 through the auth provider's JWKS, or HS256 with
//! the shared `AUTH_COOKIE_SECRET` for zOS self-signed tokens.

use jsonwebtoken::{decode, decode_header, Algorithm, DecodingKey, Validation};
use serde::{Deserialize, Serialize};

use super::jwks::get_decoding_key;
use crate::error::ApiError;
use crate::state::AppState;

/// The KID used by zOS self-signed HS256 tokens.
/// Must match the value used by aura-network and zero-payments-server.
pub const SELF_SIGNED_KID: &str = "jFNXMnFjGrSoDafnLQBohoCNalWcFcTjnKEbkRzWFBHyYJFikdLMHP";

/// JWT claims structure for ZID/zOS tokens.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct JwtClaims {
    /// User ID (UUID format, present in zOS HS256 tokens).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub id: Option<String>,
    /// Subject (auth0|... for RS256, or UUID for some tokens).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub sub: Option<String>,
    /// Audience (can be string or array).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub aud: Option<serde_json::Value>,
    /// Issuer.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub iss: Option<String>,
    /// Expiration time.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub exp: Option<i64>,
    /// Issued at.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub iat: Option<i64>,
}

impl JwtClaims {
    /// Get the user ID, preferring `id` field over `sub`.
    #[must_use]
    pub fn user_id(&self) -> Option<&str> {
        self.id.as_deref().or(self.sub.as_deref())
    }
}

/// Validate a JWT token — supports both RS256 (JWKS) and HS256 (shared secret).
///
/// HS256 tokens from zOS use a specific KID (`SELF_SIGNED_KID`). All other tokens
/// are validated via RS256 JWKS, matching the pattern from aura-network.
pub async fn validate_jwt(token: &str, state: &AppState) -> Result<JwtClaims, ApiError> {
    let header = decode_header(token).map_err(|e| {
        tracing::debug!(error = %e, "Failed to decode JWT header");
        ApiError::Unauthorized
    })?;
    let kid = header.kid.as_deref().unwrap_or("");
    if kid == SELF_SIGNED_KID {
        return validate_hs256(token, state);
    }

    let decoding_key = get_decoding_key(Some(kid), state).await?;
    let mut validation = Validation::new(Algorithm::RS256);
    validation.set_audience(&[&state.config.auth_audience]);
    validation.set_issuer(&[&state.config.auth_base_url]);
    let token_data = decode::<JwtClaims>(token, &decoding_key, &validation).map_err(|e| {
        tracing::debug!(error = %e, "RS256 JWT validation failed");
        ApiError::Unauthorized
    })?;
    Ok(token_data.claims)
}

/// Validate an HS256 self-signed token from zOS.
///
/// These tokens use a shared secret (`AUTH_COOKIE_SECRET`) and may not include
/// standard claims like exp/aud — matches aura-network's behavior. An `exp`
/// that is present is still checked.
fn validate_hs256(token: &str, state: &AppState) -> Result<JwtClaims, ApiError> {
    let secret = state
        .config
        .auth_cookie_secret
        .as_deref()
        .filter(|s| !s.is_empty())
        .ok_or_else(|| {
            tracing::debug!("HS256 token received but AUTH_COOKIE_SECRET not configured");
            ApiError::Unauthorized
        })?;

    let key = DecodingKey::from_secret(secret.as_bytes());
    let mut validation = Validation::new(Algorithm::HS256);
    // zOS API sets exp to 1 year from issuance on self-signed tokens
    validation.validate_aud = false;
    validation.required_spec_claims.clear();

    let token_data = decode::<JwtClaims>(token, &key, &validation).map_err(|e| {
        tracing::debug!(error = %e, "HS256 JWT validation failed");
        ApiError::Unauthorized
    })?;
    Ok(token_data.claims)
}
