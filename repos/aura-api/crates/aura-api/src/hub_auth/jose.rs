//! The small part of JOSE that hub tokens need: compact EdDSA JWTs over
//! Ed25519 keys, and RFC 7638 thumbprints of Ed25519 JWKs.
//!
//! Only `alg: EdDSA` is read, signatures are checked with
//! `verify_strict`, and nothing here trusts a key a token names unless
//! the caller hands it in (a DPoP proof's `jwk` is checked against the
//! thumbprint its token is bound to).

use base64::engine::general_purpose::URL_SAFE_NO_PAD;
use base64::Engine;
use ed25519_dalek::{Signature, Signer, SigningKey, VerifyingKey};
use serde::de::DeserializeOwned;
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};

/// Longest JWT looked at.
const MAX_JWT_LEN: usize = 8 * 1024;

/// Why a JWT, a proof or a key wasn't accepted. The reason stays at
/// debug level; callers answer a plain 401.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
#[error("refused: {0}")]
pub struct Refused(pub &'static str);

/// An Ed25519 public key as a JWK (`kty` `OKP`, `crv` `Ed25519`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Jwk {
    pub kty: String,
    pub crv: String,
    /// The key's 32 bytes, base64url without padding.
    pub x: String,
}

impl Jwk {
    /// The JWK of `key`.
    #[must_use]
    pub fn of(key: &VerifyingKey) -> Self {
        Self {
            kty: "OKP".to_string(),
            crv: "Ed25519".to_string(),
            x: URL_SAFE_NO_PAD.encode(key.to_bytes()),
        }
    }

    /// The key, if this is a well-formed Ed25519 JWK.
    ///
    /// # Errors
    /// [`Refused`] for another key type, curve, or bytes that aren't a key.
    pub fn key(&self) -> Result<VerifyingKey, Refused> {
        if self.kty != "OKP" || self.crv != "Ed25519" {
            return Err(Refused("not an Ed25519 key"));
        }
        let bytes: [u8; 32] = URL_SAFE_NO_PAD
            .decode(&self.x)
            .ok()
            .and_then(|bytes| bytes.try_into().ok())
            .ok_or(Refused("a key that isn't 32 bytes"))?;
        VerifyingKey::from_bytes(&bytes).map_err(|_| Refused("not a valid Ed25519 key"))
    }

    /// Its RFC 7638 thumbprint: SHA-256 of the required members in
    /// lexicographic order, base64url.
    ///
    /// # Errors
    /// [`Refused`] when it isn't a well-formed Ed25519 JWK.
    pub fn thumbprint(&self) -> Result<String, Refused> {
        let key = self.key()?;
        Ok(thumbprint(&key))
    }
}

/// The RFC 7638 thumbprint of an Ed25519 key.
#[must_use]
pub fn thumbprint(key: &VerifyingKey) -> String {
    let x = URL_SAFE_NO_PAD.encode(key.to_bytes());
    let canonical = format!(r#"{{"crv":"Ed25519","kty":"OKP","x":"{x}"}}"#);
    URL_SAFE_NO_PAD.encode(Sha256::digest(canonical.as_bytes()))
}

/// base64url (no padding) of SHA-256 of `text`: a DPoP proof's `ath`.
#[must_use]
pub fn sha256_b64(text: &str) -> String {
    URL_SAFE_NO_PAD.encode(Sha256::digest(text.as_bytes()))
}

/// `header.claims.signature`, signed with `key`.
///
/// # Errors
/// [`Refused`] only when a part can't be encoded as JSON.
pub fn sign<H: Serialize, C: Serialize>(
    key: &SigningKey,
    header: &H,
    claims: &C,
) -> Result<String, Refused> {
    let header = serde_json::to_vec(header).map_err(|_| Refused("a header that isn't JSON"))?;
    let claims = serde_json::to_vec(claims).map_err(|_| Refused("claims that aren't JSON"))?;
    let signed = format!(
        "{}.{}",
        URL_SAFE_NO_PAD.encode(header),
        URL_SAFE_NO_PAD.encode(claims)
    );
    let signature = key.sign(signed.as_bytes());
    Ok(format!(
        "{signed}.{}",
        URL_SAFE_NO_PAD.encode(signature.to_bytes())
    ))
}

/// A JWT split into its parts, its header read, its signature unchecked.
pub struct Unverified<'a, H> {
    pub header: H,
    signed: &'a str,
    payload: &'a str,
    signature: &'a str,
}

/// The header every JWT read here must have.
#[derive(Deserialize)]
struct Alg {
    alg: String,
}

/// Split `token` and read its header as `H`, requiring `alg: EdDSA`.
///
/// # Errors
/// [`Refused`] for anything that isn't a compact EdDSA JWT.
pub fn read<H: DeserializeOwned>(token: &str) -> Result<Unverified<'_, H>, Refused> {
    if token.len() > MAX_JWT_LEN {
        return Err(Refused("too long"));
    }
    let (signed, signature) = token.rsplit_once('.').ok_or(Refused("not a JWT"))?;
    let (header, payload) = signed.split_once('.').ok_or(Refused("not a JWT"))?;
    let alg: Alg = decode(header)?;
    if alg.alg != "EdDSA" {
        return Err(Refused("not EdDSA"));
    }
    Ok(Unverified {
        header: decode(header)?,
        signed,
        payload,
        signature,
    })
}

impl<H> Unverified<'_, H> {
    /// The claims, if `key` signed the token.
    ///
    /// # Errors
    /// [`Refused`] for a bad signature or claims that aren't `C`.
    pub fn verify<C: DeserializeOwned>(&self, key: &VerifyingKey) -> Result<C, Refused> {
        let signature = URL_SAFE_NO_PAD
            .decode(self.signature)
            .ok()
            .and_then(|bytes| Signature::from_slice(&bytes).ok())
            .ok_or(Refused("a malformed signature"))?;
        key.verify_strict(self.signed.as_bytes(), &signature)
            .map_err(|_| Refused("a bad signature"))?;
        decode(self.payload)
    }

    /// The claims without checking the signature: only to find the key
    /// to check it with, never to trust.
    ///
    /// # Errors
    /// [`Refused`] for claims that aren't `C`.
    pub fn peek<C: DeserializeOwned>(&self) -> Result<C, Refused> {
        decode(self.payload)
    }
}

fn decode<T: DeserializeOwned>(part: &str) -> Result<T, Refused> {
    let bytes = URL_SAFE_NO_PAD
        .decode(part)
        .map_err(|_| Refused("a part isn't base64url"))?;
    serde_json::from_slice(&bytes).map_err(|_| Refused("a part isn't the JSON expected"))
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::{json, Value};

    fn key(seed: u8) -> SigningKey {
        SigningKey::from_bytes(&[seed; 32])
    }

    #[test]
    fn a_signed_jwt_verifies_with_its_key_only() {
        let token = sign(&key(1), &json!({"alg": "EdDSA"}), &json!({"a": 1})).unwrap();
        let read = read::<Value>(&token).unwrap();
        let claims: Value = read.verify(&key(1).verifying_key()).unwrap();
        assert_eq!(claims["a"], 1);
        assert!(read.verify::<Value>(&key(2).verifying_key()).is_err());
    }

    #[test]
    fn only_eddsa_is_read() {
        for alg in ["none", "HS256", "RS256"] {
            let token = sign(&key(1), &json!({ "alg": alg }), &json!({})).unwrap();
            assert!(read::<Value>(&token).is_err(), "{alg}");
        }
        assert!(read::<Value>("a.b").is_err());
    }

    /// RFC 8037 appendix A.3's thumbprint of its example Ed25519 key.
    #[test]
    fn the_thumbprint_is_rfc_7638s() {
        let jwk = Jwk {
            kty: "OKP".into(),
            crv: "Ed25519".into(),
            x: "11qYAYKxCrfVS_7TyWQHOg7hcvPapiMlrwIaaPcHURo".into(),
        };
        assert_eq!(
            jwk.thumbprint().unwrap(),
            "kPrK_qmxVWaYVA9wwBF6Iuo3vVzz7TxHCTwXBygrS4k"
        );
        let mut rsa = jwk;
        rsa.kty = "RSA".into();
        assert!(rsa.thumbprint().is_err());
    }
}
