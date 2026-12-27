//! Hub tokens: what aura-api issues a hub for its grant, signed with
//! aura-api's own Ed25519 key (`AURA_API_HUB_SIGNING_KEY`) and published
//! at `/.well-known/jwks.json`.
//!
//! A hub token is an `at+jwt` naming the user (`sub`), their org and
//! aura-db user (`org`, `uid`), the hub (`hub_id`), its scopes and the
//! thumbprint of the hub's key (`cnf.jkt`). It lasts [`HUB_TOKEN_SECS`]
//! and is accepted only with a DPoP proof signed by that key
//! (`super::dpop`), so a copy of it is useless off the hub.

use super::jose::{self, Jwk, Refused};
use aura_db::Uuid;
use base64::engine::general_purpose::{STANDARD, URL_SAFE_NO_PAD};
use base64::Engine;
use ed25519_dalek::SigningKey;
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};

/// How long a hub token lasts.
pub const HUB_TOKEN_SECS: u64 = 15 * 60;

/// Clock skew allowed on a hub token's `iat`.
const LEEWAY_SECS: u64 = 60;

/// The `typ` of a hub token's header (RFC 9068).
const TOKEN_TYP: &str = "at+jwt";

/// What a hub may do with its token. Fixed by aura-api, never chosen by
/// the hub.
pub mod scopes {
    /// Heartbeat and the state of its own `hub_id`.
    pub const SELF: &str = "hub:self";
    /// The record copy (`/v1/hub/records/*`).
    pub const RECORDS: &str = "hub:records";
    /// Model-gateway tokens for its agents.
    pub const GATEWAY: &str = "hub:gateway";
    /// Reserve a single coordinator machine (not a default scope).
    pub const COORDINATOR: &str = "hub:coordinator";
    /// Launch and reclaim the owner's agents (never granted by default).
    pub const AGENT_LAUNCH: &str = "hub:agent-launch";
    /// Follow and submit to the current enrolled queue owner. Opt-in only.
    pub const RUNNER_FOLLOW: &str = "hub:runner-follow";
    /// One-repository GitHub installation tokens and the user's GitHub
    /// link (`/v1/github/token`, `/v1/github/connections`).
    pub const GITHUB: &str = "hub:github";

    /// The scopes a new grant gets.
    pub const GRANTED: &[&str] = &[SELF, RECORDS, GATEWAY, GITHUB];
}

/// The key a hub token is bound to (RFC 7800 `cnf`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Confirmation {
    /// The RFC 7638 thumbprint of the hub's Ed25519 key.
    pub jkt: String,
}

/// A hub token's claims.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct HubClaims {
    pub iss: String,
    pub aud: String,
    /// The user, a ZID identity id.
    pub sub: String,
    /// The user's org and aura-db user: the tenant its requests run as.
    pub org: Uuid,
    pub uid: Uuid,
    pub hub_id: Uuid,
    /// Space-separated scopes.
    pub scope: String,
    pub cnf: Confirmation,
    pub iat: u64,
    pub exp: u64,
    pub jti: String,
}

impl HubClaims {
    /// Whether the token carries `scope`.
    #[must_use]
    pub fn has_scope(&self, scope: &str) -> bool {
        self.scope.split(' ').any(|have| have == scope)
    }
}

#[derive(Serialize, Deserialize)]
struct TokenHeader {
    alg: String,
    typ: String,
    kid: String,
}

/// aura-api's hub-token key.
pub struct HubSigner {
    key: SigningKey,
    kid: String,
}

impl std::fmt::Debug for HubSigner {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("HubSigner")
            .field("kid", &self.kid)
            .finish_non_exhaustive()
    }
}

impl HubSigner {
    /// The key from its 32-byte seed in base64 (standard or url-safe,
    /// padded or not), as `openssl rand -base64 32` prints it.
    ///
    /// # Errors
    /// A description (never the value) when it isn't 32 bytes of base64.
    pub fn from_base64(raw: &str) -> Result<Self, &'static str> {
        let raw = raw.trim();
        let bytes = STANDARD
            .decode(raw)
            .or_else(|_| URL_SAFE_NO_PAD.decode(raw.trim_end_matches('=')))
            .map_err(|_| "is not base64")?;
        let seed: [u8; 32] = bytes
            .try_into()
            .map_err(|_| "is not 32 bytes (make it with `openssl rand -base64 32`)")?;
        Ok(Self::from_seed(&seed))
    }

    /// The key from its seed.
    #[must_use]
    pub fn from_seed(seed: &[u8; 32]) -> Self {
        let key = SigningKey::from_bytes(seed);
        let kid = jose::thumbprint(&key.verifying_key());
        Self { key, kid }
    }

    /// Its key id: the thumbprint of its public key.
    #[must_use]
    pub fn kid(&self) -> &str {
        &self.kid
    }

    /// The JWK Set that publishes its public key.
    #[must_use]
    pub fn jwks(&self) -> Value {
        let Jwk { kty, crv, x } = Jwk::of(&self.key.verifying_key());
        json!({ "keys": [{
            "kty": kty, "crv": crv, "x": x, "kid": self.kid, "alg": "EdDSA", "use": "sig",
        }] })
    }

    /// `claims` signed as a hub token.
    ///
    /// # Errors
    /// [`Refused`] only when the claims can't be encoded.
    pub fn issue(&self, claims: &HubClaims) -> Result<String, Refused> {
        self.sign_with_typ(TOKEN_TYP, claims)
    }

    /// `claims` signed under a header of type `typ`, with this key's id.
    ///
    /// # Errors
    /// [`Refused`] only when the claims can't be encoded.
    pub fn sign_with_typ<C: Serialize>(&self, typ: &str, claims: &C) -> Result<String, Refused> {
        let header = TokenHeader {
            alg: "EdDSA".to_string(),
            typ: typ.to_string(),
            kid: self.kid.clone(),
        };
        jose::sign(&self.key, &header, claims)
    }

    /// The claims of `token` if this key issued it for `origin` and it is
    /// current at `now` (seconds since the Unix epoch).
    ///
    /// # Errors
    /// [`Refused`] for another key, type, issuer or audience, or a token
    /// that expired or isn't valid yet.
    pub fn verify(&self, token: &str, origin: &str, now: u64) -> Result<HubClaims, Refused> {
        let read = jose::read::<TokenHeader>(token)?;
        if read.header.typ != TOKEN_TYP || read.header.kid != self.kid {
            return Err(Refused("not one of our hub tokens"));
        }
        let claims: HubClaims = read.verify(&self.key.verifying_key())?;
        if claims.iss != origin || claims.aud != origin {
            return Err(Refused("another issuer or audience"));
        }
        if claims.exp <= now {
            return Err(Refused("expired"));
        }
        if claims.iat > now.saturating_add(LEEWAY_SECS) {
            return Err(Refused("issued in the future"));
        }
        Ok(claims)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const ORIGIN: &str = "https://api.aura.test";
    const NOW: u64 = 1_800_000_000;

    fn claims() -> HubClaims {
        HubClaims {
            iss: ORIGIN.into(),
            aud: ORIGIN.into(),
            sub: "user-1".into(),
            org: Uuid::from_u128(1),
            uid: Uuid::from_u128(2),
            hub_id: Uuid::from_u128(3),
            scope: "hub:self hub:records".into(),
            cnf: Confirmation { jkt: "t".into() },
            iat: NOW,
            exp: NOW + HUB_TOKEN_SECS,
            jti: "j".into(),
        }
    }

    #[test]
    fn an_issued_token_verifies_and_names_its_scopes() {
        let signer = HubSigner::from_seed(&[9; 32]);
        let token = signer.issue(&claims()).unwrap();
        let read = signer.verify(&token, ORIGIN, NOW + 10).unwrap();
        assert_eq!(read, claims());
        assert!(read.has_scope("hub:records"));
        assert!(!read.has_scope("hub:key"));
        assert!(!read.has_scope("hub"));
    }

    #[test]
    fn another_key_origin_type_or_time_is_refused() {
        let signer = HubSigner::from_seed(&[9; 32]);
        let token = signer.issue(&claims()).unwrap();
        let other = HubSigner::from_seed(&[8; 32]);
        assert!(other.verify(&token, ORIGIN, NOW).is_err());
        assert!(signer.verify(&token, "https://evil.test", NOW).is_err());
        assert!(signer.verify(&token, ORIGIN, NOW + HUB_TOKEN_SECS).is_err());
        assert!(signer.verify(&token, ORIGIN, NOW - 61).is_err());
        let proof_typed = signer.sign_with_typ("dpop+jwt", &claims()).unwrap();
        assert!(signer.verify(&proof_typed, ORIGIN, NOW).is_err());
    }

    #[test]
    fn the_key_reads_from_openssl_base64_only_at_32_bytes() {
        let seed = [7u8; 32];
        let a = HubSigner::from_base64(&STANDARD.encode(seed)).unwrap();
        let b = HubSigner::from_base64(&URL_SAFE_NO_PAD.encode(seed)).unwrap();
        assert_eq!(a.kid(), b.kid());
        assert!(HubSigner::from_base64(&STANDARD.encode([7u8; 31])).is_err());
        assert!(HubSigner::from_base64("not base64!").is_err());
        assert_eq!(a.jwks()["keys"][0]["kid"], a.kid());
        assert!(!format!("{a:?}").contains(&STANDARD.encode(seed)));
    }
}
