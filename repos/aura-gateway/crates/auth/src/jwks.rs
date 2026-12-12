//! A published key set (`/.well-known/jwks.json`), cached.
//!
//! Keys are kept for [`JwksTiming::ttl`]. A token whose key id isn't in
//! the cache fetches the set again, so a rotated-in key is picked up at
//! once; to keep made-up key ids from turning every request into a fetch,
//! the set is fetched at most once per [`JwksTiming::min_refresh`] for an
//! unknown key id, and one fetch at a time.

use std::collections::HashMap;
use std::sync::Arc;
use std::time::{Duration, Instant};
use tokio::sync::{Mutex, RwLock};

use jsonwebtoken::DecodingKey;
use serde::Deserialize;

/// How long a fetched key set is kept.
const CACHE_TTL: Duration = Duration::from_secs(300);

/// The shortest time between two fetches caused by an unknown key id.
const MIN_REFRESH: Duration = Duration::from_secs(10);

/// The longest a key set fetch may take.
const FETCH_TIMEOUT: Duration = Duration::from_secs(10);

/// Which keys of the set are taken; the rest are skipped.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum KeyKind {
    /// RSA keys (`n`, `e`), for RS256.
    Rsa,
    /// Ed25519 keys (`kty` `OKP`, `crv` `Ed25519`, `x`), for EdDSA.
    Ed25519,
}

/// How long keys are kept and how often an unknown key id may refetch.
#[derive(Debug, Clone, Copy)]
pub(crate) struct JwksTiming {
    pub(crate) ttl: Duration,
    pub(crate) min_refresh: Duration,
}

impl Default for JwksTiming {
    fn default() -> Self {
        Self {
            ttl: CACHE_TTL,
            min_refresh: MIN_REFRESH,
        }
    }
}

#[derive(Debug, Deserialize)]
struct JwksResponse {
    keys: Vec<JwkKey>,
}

#[derive(Debug, Deserialize)]
struct JwkKey {
    kid: Option<String>,
    kty: Option<String>,
    crv: Option<String>,
    n: Option<String>,
    e: Option<String>,
    x: Option<String>,
}

impl JwkKey {
    fn decoding_key(&self, kind: KeyKind) -> Option<DecodingKey> {
        match kind {
            KeyKind::Rsa => {
                DecodingKey::from_rsa_components(self.n.as_deref()?, self.e.as_deref()?).ok()
            }
            KeyKind::Ed25519 => {
                if self.kty.as_deref() != Some("OKP") || self.crv.as_deref() != Some("Ed25519") {
                    return None;
                }
                DecodingKey::from_ed_components(self.x.as_deref()?).ok()
            }
        }
    }
}

struct CacheState {
    keys: HashMap<String, DecodingKey>,
    fetched_at: Instant,
}

#[derive(Clone)]
pub(crate) struct JwksClient {
    jwks_url: String,
    kind: KeyKind,
    timing: JwksTiming,
    http: reqwest::Client,
    cache: Arc<RwLock<Option<CacheState>>>,
    /// Held while fetching, so concurrent misses fetch once.
    fetching: Arc<Mutex<()>>,
}

impl JwksClient {
    /// The key set at `jwks_url`, taking keys of `kind`.
    pub(crate) fn new(jwks_url: String, kind: KeyKind, timing: JwksTiming) -> Self {
        let http = reqwest::Client::builder()
            .timeout(FETCH_TIMEOUT)
            .build()
            .unwrap_or_default();
        Self {
            jwks_url,
            kind,
            timing,
            http,
            cache: Arc::new(RwLock::new(None)),
            fetching: Arc::new(Mutex::new(())),
        }
    }

    /// Auth0's key set for `auth0_domain`.
    pub(crate) fn auth0(auth0_domain: &str) -> Self {
        Self::new(
            format!("https://{auth0_domain}/.well-known/jwks.json"),
            KeyKind::Rsa,
            JwksTiming::default(),
        )
    }

    /// The key with id `kid`, fetching the set when it isn't cached.
    pub(crate) async fn get_key(&self, kid: &str) -> Result<DecodingKey, String> {
        if let Some(found) = self.cached(kid).await {
            return found;
        }
        let _fetching = self.fetching.lock().await;
        // Another request may have fetched while this one waited.
        if let Some(found) = self.cached(kid).await {
            return found;
        }
        self.refresh_and_get(kid).await
    }

    /// The cached answer for `kid`, or `None` when the set must be fetched.
    async fn cached(&self, kid: &str) -> Option<Result<DecodingKey, String>> {
        let cache = self.cache.read().await;
        let state = cache.as_ref()?;
        let age = state.fetched_at.elapsed();
        if age >= self.timing.ttl {
            return None;
        }
        match state.keys.get(kid) {
            Some(key) => Some(Ok(key.clone())),
            None if age < self.timing.min_refresh => Some(Err(unknown_kid(kid))),
            None => None,
        }
    }

    async fn refresh_and_get(&self, kid: &str) -> Result<DecodingKey, String> {
        let keys = self.fetch().await?;
        let result = keys.get(kid).cloned().ok_or_else(|| unknown_kid(kid));
        *self.cache.write().await = Some(CacheState {
            keys,
            fetched_at: Instant::now(),
        });
        result
    }

    async fn fetch(&self) -> Result<HashMap<String, DecodingKey>, String> {
        let jwks: JwksResponse = self
            .http
            .get(&self.jwks_url)
            .send()
            .await
            .and_then(reqwest::Response::error_for_status)
            .map_err(|e| format!("JWKS fetch failed: {e}"))?
            .json()
            .await
            .map_err(|e| format!("JWKS parse failed: {e}"))?;
        Ok(jwks
            .keys
            .iter()
            .filter_map(|key| Some((key.kid.clone()?, key.decoding_key(self.kind)?)))
            .collect())
    }
}

fn unknown_kid(kid: &str) -> String {
    format!("Key ID '{kid}' not found in JWKS")
}
