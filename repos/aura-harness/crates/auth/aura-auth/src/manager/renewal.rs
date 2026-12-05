//! Telling others that a user's plan tokens changed.
//!
//! The cloud hub passes every new token to its machines' plan secrets
//! ([`AuthManager::renewals`]), and members held on a refused sign-in
//! carry on once the tokens change ([`AuthManager::credential_epoch`]),
//! whichever aura process refreshed them.

use super::AuthManager;
use aura_core_auth::{LinkStatus, Owner};
use std::collections::hash_map::DefaultHasher;
use std::hash::{Hash, Hasher};

impl AuthManager {
    /// A count that moves each time this manager keeps new tokens (a
    /// refresh or a sign-in). Watch it to pass them on at once, as the
    /// cloud hub does to its machines' plan secrets.
    #[must_use]
    pub fn renewals(&self) -> tokio::sync::watch::Receiver<u64> {
        self.renewals.subscribe()
    }

    pub(super) fn note_renewal(&self) {
        self.renewals
            .send_modify(|count| *count = count.wrapping_add(1));
    }

    /// A digest of `owner`'s plan links as the vault's index has them:
    /// each one's id, expiry, status and plan use. It changes whenever
    /// any process over this vault refreshes a plan token, signs in or
    /// loses a sign-in, and holds no secret.
    #[must_use]
    pub fn credential_epoch(&self, owner: &Owner) -> u64 {
        let mut hasher = DefaultHasher::new();
        for link in self.vault.links_for(owner) {
            link.id.hash(&mut hasher);
            link.expires_at.timestamp_millis().hash(&mut hasher);
            matches!(link.status, LinkStatus::Active).hash(&mut hasher);
            link.plan_enabled.hash(&mut hasher);
        }
        hasher.finish()
    }
}
