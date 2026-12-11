//! DPoP proofs (RFC 9449) and the hub's exchange assertion: both JWTs
//! the hub signs with its own Ed25519 key.
//!
//! - A **proof** goes with every request that carries a hub token: it
//!   names the method and URL, is at most [`PROOF_WINDOW_SECS`] old, and
//!   its key's thumbprint must be the token's `cnf.jkt`. Its `ath` is the
//!   token's hash, so a proof made for one token can't carry another.
//! - An **assertion** is what `POST /v1/hub/token` exchanges for a hub
//!   token: `iss` the hub, `sub` its user, `aud` the token route's URL,
//!   living at most [`ASSERTION_MAX_SECS`].

use super::jose::{self, Jwk, Refused};
use aura_db::Uuid;
use ed25519_dalek::VerifyingKey;
use serde::{Deserialize, Serialize};

/// How far a proof's `iat` may be from now, either way.
pub const PROOF_WINDOW_SECS: u64 = 60;

/// The longest an assertion may live, from `iat` to `exp`.
pub const ASSERTION_MAX_SECS: u64 = 60;

/// Clock skew allowed on an assertion's `iat` and `exp`.
const LEEWAY_SECS: u64 = 30;

/// The longest `jti` taken.
const MAX_JTI_LEN: usize = 128;

/// A DPoP proof's header.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ProofHeader {
    pub typ: String,
    pub alg: String,
    pub jwk: Jwk,
}

/// A DPoP proof's claims.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ProofClaims {
    pub htm: String,
    pub htu: String,
    pub iat: u64,
    pub jti: String,
    pub ath: String,
}

/// What a proof must match.
#[derive(Debug, Clone, Copy)]
pub struct ProofTarget<'a> {
    /// The request's method, like `POST`.
    pub method: &'a str,
    /// The URL the request was for: aura-api's origin and the path.
    pub url: &'a str,
    /// The hub token the request carries.
    pub token: &'a str,
    /// The thumbprint the token is bound to.
    pub jkt: &'a str,
}

/// The proof's `jti` if `proof` is a DPoP proof for `target`, signed by
/// the key `target.jkt` names, and made within [`PROOF_WINDOW_SECS`] of
/// `now`. Replay of the `jti` is the caller's to check.
///
/// # Errors
/// [`Refused`] naming what doesn't match.
pub fn check_proof(proof: &str, target: ProofTarget<'_>, now: u64) -> Result<String, Refused> {
    let read = jose::read::<ProofHeader>(proof)?;
    if read.header.typ != "dpop+jwt" {
        return Err(Refused("not a DPoP proof"));
    }
    if read.header.jwk.thumbprint()? != target.jkt {
        return Err(Refused("a proof by another key than the token's"));
    }
    let claims: ProofClaims = read.verify(&read.header.jwk.key()?)?;
    if !claims.htm.eq_ignore_ascii_case(target.method) {
        return Err(Refused("a proof for another method"));
    }
    if without_query(&claims.htu) != target.url {
        return Err(Refused("a proof for another URL"));
    }
    if claims.iat.abs_diff(now) > PROOF_WINDOW_SECS {
        return Err(Refused("a proof too old or from the future"));
    }
    if claims.ath != jose::sha256_b64(target.token) {
        return Err(Refused("a proof for another token"));
    }
    plain_jti(claims.jti)
}

/// An exchange assertion's claims.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AssertionClaims {
    /// The hub's id.
    pub iss: Uuid,
    /// The hub's user, a zID identity id.
    pub sub: String,
    pub aud: String,
    pub jti: String,
    pub iat: u64,
    pub exp: u64,
}

/// Who an assertion says it is, read before its key is known: the hub
/// and user to look the grant up by. Nothing here is trusted until
/// [`check_assertion`] passes.
///
/// # Errors
/// [`Refused`] for anything that isn't an EdDSA JWT with these claims.
pub fn assertion_subject(assertion: &str) -> Result<(Uuid, String), Refused> {
    let claims: AssertionClaims = jose::read::<serde_json::Value>(assertion)?.peek()?;
    Ok((claims.iss, claims.sub))
}

/// The claims of `assertion` if `key` signed it for `audience`, and it
/// lives at most [`ASSERTION_MAX_SECS`] and is current at `now`.
///
/// # Errors
/// [`Refused`] naming what doesn't match.
pub fn check_assertion(
    assertion: &str,
    key: &VerifyingKey,
    audience: &str,
    now: u64,
) -> Result<AssertionClaims, Refused> {
    let claims: AssertionClaims = jose::read::<serde_json::Value>(assertion)?.verify(key)?;
    if claims.aud != audience {
        return Err(Refused("an assertion for another audience"));
    }
    if claims.exp < claims.iat || claims.exp - claims.iat > ASSERTION_MAX_SECS {
        return Err(Refused("an assertion that lives too long"));
    }
    if claims.exp.saturating_add(LEEWAY_SECS) <= now {
        return Err(Refused("an expired assertion"));
    }
    if claims.iat > now.saturating_add(LEEWAY_SECS) {
        return Err(Refused("an assertion from the future"));
    }
    plain_jti(claims.jti.clone())?;
    Ok(claims)
}

fn plain_jti(jti: String) -> Result<String, Refused> {
    if jti.is_empty() || jti.len() > MAX_JTI_LEN {
        return Err(Refused("a jti that is empty or too long"));
    }
    Ok(jti)
}

/// `url` without its query or fragment, as RFC 9449 compares `htu`.
fn without_query(url: &str) -> &str {
    url.split(['?', '#']).next().unwrap_or(url)
}

#[cfg(test)]
#[path = "dpop_tests.rs"]
mod tests;
