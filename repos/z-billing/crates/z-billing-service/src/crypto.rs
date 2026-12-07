//! Cryptographic utilities: webhook signatures and key comparison.
//!
//! HMAC checks go through [`hmac::Mac::verify_slice`], which compares in
//! constant time.

use base64::Engine;
use hmac::{Hmac, Mac};
use sha2::{Digest, Sha256};

type HmacSha256 = Hmac<Sha256>;

/// A keyed HMAC-SHA256 over `message`. `None` only if the HMAC
/// implementation refused the key, which RFC 2104 never does.
fn mac(secret: &[u8], message: &[u8]) -> Option<HmacSha256> {
    let mut mac = HmacSha256::new_from_slice(secret).ok()?;
    mac.update(message);
    Some(mac)
}

/// The hex HMAC-SHA256 of `message` under `secret` (64 characters).
#[must_use]
pub fn hmac_sha256_hex(secret: &str, message: &str) -> Option<String> {
    let mac = mac(secret.as_bytes(), message.as_bytes())?;
    Some(hex::encode(mac.finalize().into_bytes()))
}

/// The standard-base64 HMAC-SHA256 of `message` under `secret`.
#[must_use]
pub fn hmac_sha256_base64(secret: &str, message: &str) -> Option<String> {
    let mac = mac(secret.as_bytes(), message.as_bytes())?;
    Some(base64::engine::general_purpose::STANDARD.encode(mac.finalize().into_bytes()))
}

/// Whether `signature` (raw MAC bytes) is the HMAC-SHA256 of `message`
/// under `secret`, compared in constant time.
#[must_use]
pub fn verify_hmac_sha256(secret: &str, message: &str, signature: &[u8]) -> bool {
    mac(secret.as_bytes(), message.as_bytes())
        .is_some_and(|mac| mac.verify_slice(signature).is_ok())
}

/// Decode a signature sent as hex or as standard base64.
#[must_use]
pub fn decode_signature(signature: &str) -> Option<Vec<u8>> {
    let signature = signature.trim();
    if signature.len() == 64 {
        if let Ok(bytes) = hex::decode(signature) {
            return Some(bytes);
        }
    }
    base64::engine::general_purpose::STANDARD
        .decode(signature)
        .ok()
}

/// The hex SHA-256 of `data`.
#[must_use]
pub fn sha256_hex(data: &[u8]) -> String {
    hex::encode(Sha256::digest(data))
}

/// Constant-time string comparison to prevent timing attacks.
///
/// Only the length can leak, which an attacker can't use to learn a key's
/// bytes.
#[must_use]
pub fn constant_time_eq(a: &str, b: &str) -> bool {
    if a.len() != b.len() {
        return false;
    }
    a.bytes()
        .zip(b.bytes())
        .fold(0u8, |acc, (x, y)| acc | (x ^ y))
        == 0
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hmac_sha256_matches_the_rfc_4231_vector() {
        // RFC 4231 test case 2.
        let mac = hmac_sha256_hex("Jefe", "what do ya want for nothing?").unwrap();
        assert_eq!(
            mac,
            "5bdcc146bf60754e6a042426089575c75a003f089d2739839dec58b964ec3843"
        );
    }

    #[test]
    fn verifies_hex_and_base64_signatures() {
        let hex_sig = hmac_sha256_hex("secret", "body").unwrap();
        let b64_sig = hmac_sha256_base64("secret", "body").unwrap();
        for sig in [hex_sig.as_str(), b64_sig.as_str()] {
            let bytes = decode_signature(sig).unwrap();
            assert!(verify_hmac_sha256("secret", "body", &bytes));
            assert!(!verify_hmac_sha256("secret", "other", &bytes));
            assert!(!verify_hmac_sha256("wrong", "body", &bytes));
        }
        assert!(decode_signature("not base64 or hex!").is_none());
        assert!(!verify_hmac_sha256("secret", "body", b""));
    }

    #[test]
    fn sha256_hex_is_stable() {
        assert_eq!(
            sha256_hex(b"abc"),
            "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad"
        );
    }

    #[test]
    fn constant_time_eq_compares_whole_strings() {
        assert!(constant_time_eq("abc", "abc"));
        assert!(constant_time_eq("", ""));
        assert!(!constant_time_eq("abc", "abd"));
        assert!(!constant_time_eq("abc", "ab"));
        assert!(!constant_time_eq("abc", "ABC"));
    }
}
