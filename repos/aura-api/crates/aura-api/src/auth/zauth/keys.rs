//! zauth's published signing keys (`/.well-known/jwks.json`), kept for a
//! while and fetched again when a token names a key not among them.
//!
//! # Invariants
//!
//! - Only Ed25519 keys (`kty` `OKP`, `crv` `Ed25519`) with a key id are
//!   kept; anything else in the set is skipped.
//! - A key id not among the kept keys fetches the set again at most once
//!   per [`REFETCH_AFTER`], so made-up key ids can't turn every request
//!   into a call to zauth.
//! - When a fetch fails, keys already kept still check tokens: zauth being
//!   down for a moment doesn't sign everyone out.

use crate::auth::AuthError;
use base64::engine::general_purpose::URL_SAFE_NO_PAD;
use base64::Engine;
use ed25519_dalek::VerifyingKey;
use serde::Deserialize;
use std::collections::HashMap;
use std::sync::{Mutex, PoisonError};
use std::time::{Duration, Instant};

/// Shortest wait between two fetches caused by an unknown key id. Short,
/// because zauth publishes a new key before it signs with it: a token
/// under it is refused only if the keys were fetched in the seconds just
/// before.
const REFETCH_AFTER: Duration = Duration::from_secs(5);

/// Largest key set read: zauth's is a few hundred bytes.
const MAX_JWKS_BYTES: usize = 64 * 1024;

#[derive(Deserialize)]
struct Jwks {
    keys: Vec<Jwk>,
}

#[derive(Deserialize)]
struct Jwk {
    kty: String,
    crv: Option<String>,
    kid: Option<String>,
    x: Option<String>,
}

#[derive(Default)]
struct Kept {
    keys: HashMap<String, VerifyingKey>,
    /// When the keys were last fetched, or a fetch last failed.
    fetched_at: Option<Instant>,
    /// Whether that last fetch failed.
    failed: bool,
}

/// What the kept keys say about one key id.
#[derive(Debug, PartialEq)]
struct Lookup {
    key: Option<VerifyingKey>,
    /// The keys should be fetched (again) first.
    due: bool,
    /// The last fetch failed, so a missing key may just be unknown yet.
    failed: bool,
}

/// The keys, and where and how often to fetch them.
pub(super) struct KeySet {
    http: reqwest::Client,
    url: String,
    max_age: Duration,
    kept: Mutex<Kept>,
}

impl KeySet {
    /// The keys at `origin`'s `/.well-known/jwks.json`, kept `max_age`.
    pub(super) fn new(http: reqwest::Client, origin: &str, max_age: Duration) -> Self {
        Self {
            http,
            url: format!("{origin}/.well-known/jwks.json"),
            max_age,
            kept: Mutex::default(),
        }
    }

    /// The key with id `kid`.
    ///
    /// # Errors
    /// [`AuthError::Refused`] when zauth doesn't publish it,
    /// [`AuthError::Unavailable`] when the keys can't be fetched and none
    /// with that id is kept.
    pub(super) async fn key(&self, kid: &str) -> Result<VerifyingKey, AuthError> {
        let now = Instant::now();
        let found = self.lookup(kid, now);
        match found {
            Lookup {
                key: Some(key),
                due: false,
                ..
            } => return Ok(key),
            Lookup {
                due: false,
                failed: true,
                ..
            } => {
                return Err(AuthError::Unavailable(
                    "its keys couldn't be fetched".into(),
                ))
            }
            Lookup { due: false, .. } => return Err(AuthError::Refused),
            Lookup { due: true, .. } => {}
        }
        match self.fetch().await {
            Ok(keys) => {
                let key = keys.get(kid).copied();
                self.store(keys, now);
                key.ok_or(AuthError::Refused)
            }
            Err(error) => {
                // Mark the attempt so a dead zauth isn't asked on every
                // request, then fall back on a key already kept.
                let mut kept = self.lock();
                kept.fetched_at = Some(now);
                kept.failed = true;
                found.key.ok_or(error)
            }
        }
    }

    /// The kept key with id `kid`, and whether the set should be fetched:
    /// it is older than `max_age`, or lacks `kid` and was last fetched
    /// over [`REFETCH_AFTER`] ago.
    fn lookup(&self, kid: &str, now: Instant) -> Lookup {
        let kept = self.lock();
        let age = kept.fetched_at.map(|at| now.saturating_duration_since(at));
        let key = kept.keys.get(kid).copied();
        let due = match (age, key) {
            (None, _) => true,
            (Some(age), Some(_)) => age >= self.max_age,
            (Some(age), None) => age >= REFETCH_AFTER,
        };
        Lookup {
            key,
            due,
            failed: kept.failed,
        }
    }

    fn store(&self, keys: HashMap<String, VerifyingKey>, now: Instant) {
        let mut kept = self.lock();
        kept.keys = keys;
        kept.fetched_at = Some(now);
        kept.failed = false;
    }

    async fn fetch(&self) -> Result<HashMap<String, VerifyingKey>, AuthError> {
        let response = self
            .http
            .get(&self.url)
            .send()
            .await
            .map_err(|e| super::unavailable("fetching its keys", &e))?;
        if !response.status().is_success() {
            return Err(AuthError::Unavailable(format!(
                "its keys answered {}",
                response.status()
            )));
        }
        if response
            .content_length()
            .is_some_and(|len| len > MAX_JWKS_BYTES as u64)
        {
            return Err(AuthError::Unavailable("its keys are too large".into()));
        }
        let body = response
            .bytes()
            .await
            .map_err(|e| super::unavailable("reading its keys", &e))?;
        parse(&body)
    }

    fn lock(&self) -> std::sync::MutexGuard<'_, Kept> {
        // A poisoned lock only means a panic elsewhere mid-update; the map
        // is still a valid map of keys.
        self.kept.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

/// The Ed25519 keys in a JWKS document, by key id.
///
/// # Errors
/// [`AuthError::Unavailable`] when it isn't a JWKS document.
pub(super) fn parse(body: &[u8]) -> Result<HashMap<String, VerifyingKey>, AuthError> {
    if body.len() > MAX_JWKS_BYTES {
        return Err(AuthError::Unavailable("its keys are too large".into()));
    }
    let jwks: Jwks = serde_json::from_slice(body)
        .map_err(|_| AuthError::Unavailable("its keys aren't a JWKS document".into()))?;
    Ok(jwks.keys.into_iter().filter_map(ed25519).collect())
}

/// `jwk` as a key id and Ed25519 key, if it is one.
fn ed25519(jwk: Jwk) -> Option<(String, VerifyingKey)> {
    if jwk.kty != "OKP" || jwk.crv.as_deref() != Some("Ed25519") {
        return None;
    }
    let kid = jwk.kid.filter(|kid| !kid.is_empty())?;
    let bytes = URL_SAFE_NO_PAD.decode(jwk.x?).ok()?;
    let key = VerifyingKey::from_bytes(&bytes.try_into().ok()?).ok()?;
    Some((kid, key))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_ed25519_keys_with_an_id_are_kept() {
        let x = URL_SAFE_NO_PAD.encode(
            ed25519_dalek::SigningKey::from_bytes(&[7; 32])
                .verifying_key()
                .to_bytes(),
        );
        let body = serde_json::json!({ "keys": [
            { "kty": "OKP", "crv": "Ed25519", "kid": "key_epoch_1", "x": x, "alg": "EdDSA" },
            { "kty": "OKP", "crv": "Ed25519", "x": x },
            { "kty": "OKP", "crv": "X25519", "kid": "enc", "x": x },
            { "kty": "RSA", "kid": "rsa", "n": "AQAB", "e": "AQAB" },
            { "kty": "OKP", "crv": "Ed25519", "kid": "short", "x": "AAAA" },
        ]});
        let keys = parse(body.to_string().as_bytes()).unwrap();
        assert_eq!(keys.keys().collect::<Vec<_>>(), ["key_epoch_1"]);
    }

    #[test]
    fn keys_are_fetched_when_old_or_for_an_unknown_id_at_most_every_few_seconds() {
        let set = KeySet::new(
            reqwest::Client::new(),
            "http://127.0.0.1:9",
            Duration::from_secs(600),
        );
        let start = Instant::now();
        assert!(set.lookup("k1", start).due, "nothing fetched yet");

        let key = ed25519_dalek::SigningKey::from_bytes(&[7; 32]).verifying_key();
        set.store(HashMap::from([("k1".to_string(), key)]), start);
        let at = |secs| start + Duration::from_secs(secs);
        let found = |key, due| Lookup {
            key,
            due,
            failed: false,
        };
        assert_eq!(set.lookup("k1", at(599)), found(Some(key), false));
        assert_eq!(set.lookup("k1", at(600)), found(Some(key), true), "too old");
        assert_eq!(
            set.lookup("k2", at(4)),
            found(None, false),
            "asked too soon"
        );
        assert_eq!(set.lookup("k2", at(5)), found(None, true), "rotated?");
    }

    #[test]
    fn a_document_that_isnt_a_key_set_is_unavailable() {
        for body in [&b"<html>"[..], b"{}", b"{\"keys\":7}"] {
            assert!(matches!(parse(body), Err(AuthError::Unavailable(_))));
        }
    }
}
