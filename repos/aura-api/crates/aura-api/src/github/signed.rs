//! [`Sealer`]: small HMAC-SHA256-signed tokens for the connect flow's
//! `state` and the confirm page's `pending` form field.
//!
//! A token is `base64url(json) "." base64url(mac)`, the MAC over the
//! token's kind and its payload, so a `state` is never taken as a
//! `pending` or the other way round. Every payload carries `exp` (Unix
//! seconds), checked on opening. The key is the App's OAuth client
//! secret, which only aura-api holds.

use base64::engine::general_purpose::URL_SAFE_NO_PAD;
use base64::Engine;
use ring::hmac;
use serde::de::DeserializeOwned;
use serde::{Deserialize, Serialize};

/// Why a sealed token was refused.
#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
pub enum SealError {
    /// Not one of ours, altered, or of another kind.
    #[error("the link is not valid")]
    Bad,
    /// Ours, but past its `exp`.
    #[error("the link has expired")]
    Expired,
}

/// What every sealed payload carries: when it stops being taken.
#[derive(Deserialize)]
struct Expiry {
    exp: u64,
}

/// Signs and opens sealed tokens with one key.
pub struct Sealer {
    key: hmac::Key,
}

impl std::fmt::Debug for Sealer {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("Sealer([redacted])")
    }
}

impl Sealer {
    /// A sealer keyed with `secret`.
    #[must_use]
    pub fn new(secret: &[u8]) -> Self {
        Self {
            key: hmac::Key::new(hmac::HMAC_SHA256, secret),
        }
    }

    /// `payload` sealed as a token of `kind`. The payload must carry an
    /// `exp` field to be opened.
    ///
    /// # Errors
    /// Only when the payload can't be encoded as JSON.
    pub fn seal<T: Serialize>(&self, kind: &str, payload: &T) -> Result<String, SealError> {
        let json = serde_json::to_vec(payload).map_err(|_| SealError::Bad)?;
        let body = URL_SAFE_NO_PAD.encode(json);
        let mac = hmac::sign(&self.key, &signed_text(kind, &body));
        Ok(format!("{body}.{}", URL_SAFE_NO_PAD.encode(mac.as_ref())))
    }

    /// The payload of `token` if this key sealed it as `kind` and it is
    /// current at `now` (Unix seconds).
    ///
    /// # Errors
    /// [`SealError::Bad`] for anything not sealed here as `kind`,
    /// [`SealError::Expired`] past its `exp`.
    pub fn open<T: DeserializeOwned>(
        &self,
        kind: &str,
        token: &str,
        now: u64,
    ) -> Result<T, SealError> {
        let (body, mac) = token.trim().split_once('.').ok_or(SealError::Bad)?;
        let mac = URL_SAFE_NO_PAD.decode(mac).map_err(|_| SealError::Bad)?;
        hmac::verify(&self.key, &signed_text(kind, body), &mac).map_err(|_| SealError::Bad)?;
        let json = URL_SAFE_NO_PAD.decode(body).map_err(|_| SealError::Bad)?;
        let Expiry { exp } = serde_json::from_slice(&json).map_err(|_| SealError::Bad)?;
        if exp <= now {
            return Err(SealError::Expired);
        }
        serde_json::from_slice(&json).map_err(|_| SealError::Bad)
    }
}

fn signed_text(kind: &str, body: &str) -> Vec<u8> {
    format!("aura-github-{kind}.{body}").into_bytes()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[derive(Debug, PartialEq, Serialize, Deserialize)]
    struct Payload {
        who: String,
        exp: u64,
    }

    fn payload(exp: u64) -> Payload {
        Payload {
            who: "u".into(),
            exp,
        }
    }

    #[test]
    fn a_sealed_token_opens_once_for_its_kind_until_it_expires() {
        let sealer = Sealer::new(b"secret");
        let token = sealer.seal("state", &payload(100)).unwrap();
        assert_eq!(
            sealer.open::<Payload>("state", &token, 99),
            Ok(payload(100))
        );
        assert_eq!(
            sealer.open::<Payload>("state", &token, 100),
            Err(SealError::Expired)
        );
        assert_eq!(
            sealer.open::<Payload>("pending", &token, 1),
            Err(SealError::Bad)
        );
        let other = Sealer::new(b"other");
        assert_eq!(
            other.open::<Payload>("state", &token, 1),
            Err(SealError::Bad)
        );
    }

    #[test]
    fn an_altered_token_is_refused() {
        let sealer = Sealer::new(b"secret");
        let token = sealer.seal("state", &payload(100)).unwrap();
        let (body, mac) = token.split_once('.').unwrap();
        let forged_body = URL_SAFE_NO_PAD.encode(br#"{"who":"x","exp":100}"#);
        for bad in [
            format!("{forged_body}.{mac}"),
            format!("{body}.AAAA"),
            body.to_string(),
            String::new(),
        ] {
            assert_eq!(
                sealer.open::<Payload>("state", &bad, 1),
                Err(SealError::Bad)
            );
        }
    }
}
