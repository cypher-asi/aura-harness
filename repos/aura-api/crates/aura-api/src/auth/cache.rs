//! Accepted sign-ins, by token fingerprint, for a short TTL.

use super::ZosUserId;
use sha2::{Digest, Sha256};
use std::collections::HashMap;
use std::sync::{Mutex, PoisonError};
use std::time::{Duration, Instant};

/// Most sign-ins remembered at once; past it, new ones are not cached
/// until old ones expire, which only costs a call to the gateway.
const CAPACITY: usize = 10_000;

/// A token's SHA-256: what the cache keys on instead of the token.
pub(super) type Fingerprint = [u8; 32];

pub(super) fn fingerprint(token: &str) -> Fingerprint {
    Sha256::digest(token.as_bytes()).into()
}

pub(super) struct TokenCache {
    ttl: Duration,
    entries: Mutex<HashMap<Fingerprint, (ZosUserId, Instant)>>,
}

impl TokenCache {
    pub(super) fn new(ttl: Duration) -> Self {
        Self {
            ttl,
            entries: Mutex::default(),
        }
    }

    /// The user of a sign-in accepted less than the TTL before `now`.
    pub(super) fn get(&self, key: &Fingerprint, now: Instant) -> Option<ZosUserId> {
        // A poisoned lock only means a panic elsewhere mid-insert; the map
        // is still a valid map of fingerprints, so keep using it.
        let entries = self.entries.lock().unwrap_or_else(PoisonError::into_inner);
        let (user, at) = entries.get(key)?;
        (now.saturating_duration_since(*at) < self.ttl).then(|| user.clone())
    }

    /// Remember that the token with `key` signs in as `user`, as of `now`.
    pub(super) fn insert(&self, key: Fingerprint, user: ZosUserId, now: Instant) {
        if self.ttl.is_zero() {
            return;
        }
        let mut entries = self.entries.lock().unwrap_or_else(PoisonError::into_inner);
        if entries.len() >= CAPACITY {
            entries.retain(|_, (_, at)| now.saturating_duration_since(*at) < self.ttl);
        }
        if entries.len() < CAPACITY {
            entries.insert(key, (user, now));
        }
    }
}
