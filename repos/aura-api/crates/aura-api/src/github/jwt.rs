//! [`AppKey`]: the GitHub App's RS256 JWT, made with `ring` (the
//! workspace avoids jsonwebtoken and `rsa`; see the root `Cargo.toml`).
//!
//! GitHub takes a JWT of at most 10 minutes, `iss` the App's id, to call
//! the App's own endpoints (`GET /app`, installation tokens). `iat` is
//! back-dated a minute for clock drift, as GitHub advises.

use base64::engine::general_purpose::{STANDARD, URL_SAFE_NO_PAD};
use base64::Engine;
use ring::rand::SystemRandom;
use ring::signature::{RsaKeyPair, RSA_PKCS1_SHA256};
use serde_json::json;

/// How far back a JWT's `iat` is set, for clock drift.
const BACKDATE_SECS: u64 = 60;
/// How long after now a JWT expires: under GitHub's 10-minute cap.
const LIFETIME_SECS: u64 = 540;

/// The App's private key and id. Never printed.
pub struct AppKey {
    app_id: u64,
    pair: RsaKeyPair,
    rng: SystemRandom,
}

impl std::fmt::Debug for AppKey {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("AppKey")
            .field("app_id", &self.app_id)
            .finish_non_exhaustive()
    }
}

impl AppKey {
    /// The key of App `app_id` from its PEM text: PKCS#1 (`BEGIN RSA
    /// PRIVATE KEY`, as GitHub gives it) or PKCS#8 (`BEGIN PRIVATE KEY`).
    ///
    /// # Errors
    /// A description, never the key, when it isn't an RSA private key.
    pub fn from_pem(app_id: u64, pem: &str) -> Result<Self, &'static str> {
        let pem = pem.replace("\\n", "\n");
        let (label, der) = pem_body(&pem).ok_or("is not a PEM private key")?;
        let pair = match label.as_str() {
            "RSA PRIVATE KEY" => RsaKeyPair::from_der(&der),
            "PRIVATE KEY" => RsaKeyPair::from_pkcs8(&der),
            _ => return Err("is not an RSA private key (BEGIN RSA PRIVATE KEY)"),
        }
        .map_err(|_| "is not an RSA private key ring accepts (2048 bits or more)")?;
        Ok(Self {
            app_id,
            pair,
            rng: SystemRandom::new(),
        })
    }

    /// The App's id.
    #[must_use]
    pub const fn app_id(&self) -> u64 {
        self.app_id
    }

    /// A JWT for the App's endpoints, issued at `now` (Unix seconds).
    ///
    /// # Errors
    /// Only when `ring` can't sign, which a key it accepted doesn't do.
    pub fn jwt(&self, now: u64) -> Result<String, &'static str> {
        let header = json!({ "alg": "RS256", "typ": "JWT" });
        let claims = json!({
            "iat": now.saturating_sub(BACKDATE_SECS),
            "exp": now + LIFETIME_SECS,
            "iss": self.app_id.to_string(),
        });
        let signed = format!(
            "{}.{}",
            URL_SAFE_NO_PAD.encode(header.to_string()),
            URL_SAFE_NO_PAD.encode(claims.to_string())
        );
        let mut signature = vec![0; self.pair.public().modulus_len()];
        self.pair
            .sign(
                &RSA_PKCS1_SHA256,
                &self.rng,
                signed.as_bytes(),
                &mut signature,
            )
            .map_err(|_| "the App's JWT could not be signed")?;
        Ok(format!("{signed}.{}", URL_SAFE_NO_PAD.encode(signature)))
    }

    /// The public key, DER `RSAPublicKey`, for checking signatures.
    #[cfg(test)]
    pub(crate) fn public_der(&self) -> &[u8] {
        self.pair.public().as_ref()
    }
}

/// The label and decoded body of the first PEM block in `pem`.
fn pem_body(pem: &str) -> Option<(String, Vec<u8>)> {
    let mut lines = pem.lines().map(str::trim).filter(|line| !line.is_empty());
    let label = lines
        .next()?
        .strip_prefix("-----BEGIN ")?
        .strip_suffix("-----")?
        .to_string();
    let end = format!("-----END {label}-----");
    let mut body = String::new();
    for line in lines {
        if line == end {
            return STANDARD.decode(body).ok().map(|der| (label, der));
        }
        body.push_str(line);
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;
    use ring::signature::{UnparsedPublicKey, RSA_PKCS1_2048_8192_SHA256};
    use serde_json::Value;

    const PKCS1: &str = include_str!("test_key.pem");
    const PKCS8: &str = include_str!("test_key_pkcs8.pem");

    fn part(token: &str, index: usize) -> Value {
        let raw = token.split('.').nth(index).unwrap();
        serde_json::from_slice(&URL_SAFE_NO_PAD.decode(raw).unwrap()).unwrap()
    }

    #[test]
    fn a_jwt_is_rs256_for_the_app_and_verifies() {
        let key = AppKey::from_pem(4242, PKCS1).unwrap();
        let token = key.jwt(1_800_000_000).unwrap();
        assert_eq!(token.split('.').count(), 3);
        assert_eq!(part(&token, 0), json!({ "alg": "RS256", "typ": "JWT" }));
        assert_eq!(
            part(&token, 1),
            json!({ "iat": 1_799_999_940_u64, "exp": 1_800_000_540_u64, "iss": "4242" })
        );
        let (signed, signature) = token.rsplit_once('.').unwrap();
        let public = UnparsedPublicKey::new(&RSA_PKCS1_2048_8192_SHA256, key.public_der());
        public
            .verify(
                signed.as_bytes(),
                &URL_SAFE_NO_PAD.decode(signature).unwrap(),
            )
            .unwrap();
        assert!(public.verify(b"another", &[0; 256]).is_err());
    }

    #[test]
    fn pkcs8_and_one_line_escaped_keys_read_too() {
        let pkcs8 = AppKey::from_pem(1, PKCS8).unwrap();
        let pkcs1 = AppKey::from_pem(1, &PKCS1.replace('\n', "\\n")).unwrap();
        assert_eq!(pkcs8.public_der(), pkcs1.public_der());
        assert!(!format!("{pkcs1:?}").contains("PRIVATE"));
    }

    #[test]
    fn anything_else_is_refused_without_showing_it() {
        let truncated: String = PKCS1.lines().take(5).collect::<Vec<_>>().join("\n");
        let mangled = PKCS1.replace("MII", "AAA");
        for bad in [
            "",
            "hush",
            truncated.as_str(),
            mangled.as_str(),
            "-----BEGIN CERTIFICATE-----\nAAAA\n-----END CERTIFICATE-----",
        ] {
            let why = AppKey::from_pem(1, bad).unwrap_err();
            assert!(!why.contains("hush"), "{why}");
        }
    }
}
