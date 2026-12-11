//! Checking a zauth access token locally: an EdDSA (Ed25519) JWT whose
//! key id names one of zauth's published keys.
//!
//! Only what zauth issues is accepted: `alg` must be `EdDSA` and `kid`
//! present (no `none`, no HMAC, no key taken from the token itself); the
//! signature is checked with `verify_strict`; `iss` and `aud` must match
//! the settings; `exp` must be ahead and `nbf`, when present, behind, each
//! within [`LEEWAY_SECS`] of clock skew.

use crate::AuthError;
use base64::engine::general_purpose::URL_SAFE_NO_PAD;
use base64::Engine;
use ed25519_dalek::{Signature, VerifyingKey};
use serde::de::DeserializeOwned;
use serde::Deserialize;

/// Longest token looked at: zauth's are well under 2 KB.
const MAX_TOKEN_LEN: usize = 8 * 1024;

/// Clock skew allowed on `exp` and `nbf`, as zauth allows itself.
const LEEWAY_SECS: u64 = 60;

/// What a token must say to be accepted.
pub(super) struct Expected<'a> {
    pub issuer: &'a str,
    pub audience: &'a str,
}

/// A token split into its parts, its header read but nothing checked.
pub(super) struct Parsed<'a> {
    /// The key id the token names.
    pub kid: String,
    signed: &'a str,
    payload: &'a str,
    signature: &'a str,
}

#[derive(Deserialize)]
struct Header {
    alg: String,
    kid: Option<String>,
}

#[derive(Deserialize)]
struct Claims {
    iss: String,
    sub: String,
    aud: Audience,
    exp: u64,
    nbf: Option<u64>,
    #[serde(default)]
    iat: Option<u64>,
    #[serde(default)]
    auth_time: Option<u64>,
    #[serde(default)]
    session_id: Option<String>,
}

/// What a checked token says about its sign-in.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct Verified {
    /// The user (`sub`).
    pub sub: String,
    /// The zID session (`session_id`), when the token names one.
    pub session_id: Option<String>,
    /// When the user last proved who they are: `auth_time` when the token
    /// carries it, else `iat`.
    pub authenticated_at: Option<u64>,
}

/// `aud`: zauth sends a list; a single string is the same claim.
#[derive(Deserialize)]
#[serde(untagged)]
enum Audience {
    One(String),
    Many(Vec<String>),
}

impl Audience {
    fn contains(&self, wanted: &str) -> bool {
        match self {
            Self::One(aud) => aud == wanted,
            Self::Many(auds) => auds.iter().any(|aud| aud == wanted),
        }
    }
}

/// Split `token` and read its header.
///
/// # Errors
/// [`AuthError::Refused`] for anything that isn't a JWT with an `EdDSA`
/// header naming a key id.
pub(super) fn parse(token: &str) -> Result<Parsed<'_>, AuthError> {
    if token.len() > MAX_TOKEN_LEN {
        return Err(refused("the token is too long"));
    }
    let (signed, signature) = token.rsplit_once('.').ok_or_else(|| refused("not a JWT"))?;
    let (header, payload) = signed.split_once('.').ok_or_else(|| refused("not a JWT"))?;
    let header: Header = decode_json(header)?;
    if header.alg != "EdDSA" {
        return Err(refused("not an EdDSA token"));
    }
    let kid = header
        .kid
        .filter(|kid| !kid.is_empty())
        .ok_or_else(|| refused("no key id"))?;
    Ok(Parsed {
        kid,
        signed,
        payload,
        signature,
    })
}

/// The sign-in `token` carries if `key` signed it and its claims are
/// `expected` and current at `now` (seconds since the Unix epoch).
///
/// # Errors
/// [`AuthError::Refused`] when the signature, issuer, audience, expiry or
/// subject is wrong.
pub(super) fn verify(
    token: &Parsed<'_>,
    key: &VerifyingKey,
    expected: &Expected<'_>,
    now: u64,
) -> Result<Verified, AuthError> {
    let signature = URL_SAFE_NO_PAD
        .decode(token.signature)
        .ok()
        .and_then(|bytes| Signature::from_slice(&bytes).ok())
        .ok_or_else(|| refused("a malformed signature"))?;
    key.verify_strict(token.signed.as_bytes(), &signature)
        .map_err(|_| refused("a bad signature"))?;
    let claims: Claims = decode_json(token.payload)?;
    if claims.iss != expected.issuer {
        return Err(refused("another issuer"));
    }
    if !claims.aud.contains(expected.audience) {
        return Err(refused("another audience"));
    }
    if claims.exp.saturating_add(LEEWAY_SECS) <= now {
        return Err(refused("expired"));
    }
    if claims
        .nbf
        .is_some_and(|nbf| nbf > now.saturating_add(LEEWAY_SECS))
    {
        return Err(refused("not yet valid"));
    }
    if claims.sub.trim().is_empty() {
        return Err(refused("no subject"));
    }
    let session_id = claims.session_id.filter(|id| !id.trim().is_empty());
    Ok(Verified {
        sub: claims.sub,
        session_id,
        authenticated_at: claims.auth_time.or(claims.iat),
    })
}

/// A base64url JSON part of the token.
fn decode_json<T: DeserializeOwned>(part: &str) -> Result<T, AuthError> {
    let bytes = URL_SAFE_NO_PAD
        .decode(part)
        .map_err(|_| refused("a part isn't base64url"))?;
    serde_json::from_slice(&bytes).map_err(|_| refused("a part isn't the JSON expected"))
}

/// A refusal, with why at debug level only (never the token).
fn refused(why: &'static str) -> AuthError {
    tracing::debug!(why, "zauth token refused");
    AuthError::Refused
}

#[cfg(test)]
#[path = "jwt_tests.rs"]
mod tests;
