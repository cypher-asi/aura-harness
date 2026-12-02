//! Vault entries for cloud machines (`docs/render-network-and-vault.md`,
//! phase C1): each host-bound entry as a boxd secret, on [`crate::plans`]'
//! pattern.
//!
//! Every owner who places agents gets one unattached boxd secret per
//! host-bound entry ([`names::vault_secret`]), bound to the entry's hosts
//! and replaced in headers only. A machine lists it only when the entry's
//! access allows the machine's agent, so it holds only a `bxds_`
//! placeholder, which its node exports under the entry's variable
//! ([`VaultEnv`]); boxd's egress proxy puts the value into requests to
//! those hosts.
//!
//! [`EntrySync`] keeps the secrets current: a secret is rewritten only
//! when its entry's fingerprint changes (a rotation or a rekey), keeping
//! the placeholder, so running machines use the new value on their next
//! request. An entry deleted or no longer host-bound has its secret
//! removed; a removal boxd refuses is retried on every tick until it
//! succeeds, and shows as failing meanwhile.
//!
//! ## Invariants
//!
//! - Values go from the vault ([`VaultDeliveries::value`]) straight into
//!   a [`HostSecret`], whose `Debug` hides them. Only fingerprints are
//!   kept, and failures log the entry's name and boxd's error, never the
//!   request.
//! - This crate doesn't depend on the vault: the app implements
//!   [`VaultDeliveries`] over it.

use std::collections::{BTreeMap, BTreeSet};
use std::sync::Arc;

use aura_core_auth::Owner;
use aura_core_protocol::cloud::VaultEnv;
use aura_core_types::Access;
use parking_lot::Mutex;

use crate::names;
use crate::provider::{HostSecret, VmProvider};

/// A host-bound vault entry, without its value.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DeliveryEntry {
    /// The entry's name (`render.transfer`)
    pub name: String,
    /// The variable its placeholder is exported as on the machine
    pub env: String,
    /// The hosts its value is sent to
    pub hosts: Vec<String>,
    /// Its fingerprint: a new one means a new value to set
    pub fingerprint: String,
    /// The agents and channels whose machines may list it
    pub access: Access,
}

/// The vault as the sync reads it. Calls do blocking IO; the sync runs
/// them on the blocking pool.
pub trait VaultDeliveries: Send + Sync {
    /// Every host-bound entry.
    ///
    /// # Errors
    /// The vault can't be read; the message names no value.
    fn host_bound(&self) -> Result<Vec<DeliveryEntry>, String>;

    /// Entry `name`'s value, audited as delivered.
    ///
    /// # Errors
    /// The entry is gone, no longer host-bound, or doesn't open.
    fn value(&self, name: &str) -> Result<zeroize::Zeroizing<String>, String>;

    /// Record that entry `name`'s secret was removed.
    fn undelivered(&self, name: &str);
}

/// One secret set in boxd: its entry and the fingerprint it holds.
#[derive(Debug, Clone, PartialEq, Eq)]
struct Synced {
    entry: String,
    fingerprint: String,
    hosts: Vec<String>,
}

/// Keeps every owner's vault secrets in boxd current.
pub struct EntrySync {
    provider: Arc<dyn VmProvider>,
    vault: Arc<dyn VaultDeliveries>,
    install: String,
    /// Secrets set, by boxd name
    synced: Mutex<BTreeMap<String, Synced>>,
    /// Entries whose last set or removal failed
    failing: Mutex<BTreeSet<String>>,
}

impl std::fmt::Debug for EntrySync {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("EntrySync")
            .field("install", &self.install)
            .finish_non_exhaustive()
    }
}

impl EntrySync {
    /// The sync of this install's machines' vault secrets.
    #[must_use]
    pub fn new(
        provider: Arc<dyn VmProvider>,
        vault: Arc<dyn VaultDeliveries>,
        install: impl Into<String>,
    ) -> Self {
        Self {
            provider,
            vault,
            install: install.into(),
            synced: Mutex::new(BTreeMap::new()),
            failing: Mutex::new(BTreeSet::new()),
        }
    }

    /// Make sure every entry `agent` (hex id) may use has `owner`'s secret
    /// set and current; what its machine is to list and export. An entry
    /// boxd refuses is left out, and shows as failing.
    pub async fn ensure(&self, owner: &Owner, agent: &str) -> Vec<VaultEnv> {
        let tag = names::owner_tag(owner);
        let mut envs = Vec::new();
        for entry in self.entries().await {
            if !entry.access.allows(agent, None) {
                continue;
            }
            let secret = names::vault_secret(&tag, &self.install, &entry.env);
            if self.sync_one(&secret, &entry).await {
                envs.push(VaultEnv {
                    env: entry.env.clone(),
                    secret,
                    placeholder: None,
                });
            }
        }
        envs
    }

    /// Rewrite every secret set whose entry's value changed, and remove
    /// those whose entry is gone or no longer host-bound. A failure is
    /// retried on the next tick.
    pub async fn tick(&self) {
        let entries: BTreeMap<String, DeliveryEntry> = self
            .entries()
            .await
            .into_iter()
            .map(|entry| (entry.name.clone(), entry))
            .collect();
        let synced: Vec<(String, Synced)> = self.synced.lock().clone().into_iter().collect();
        for (secret, held) in synced {
            match entries.get(&held.entry) {
                Some(entry) => {
                    self.sync_one(&secret, entry).await;
                }
                None => self.remove(&secret, &held.entry).await,
            }
        }
    }

    /// The entries whose last delivery or removal failed, by name.
    #[must_use]
    pub fn failing(&self) -> Vec<String> {
        self.failing.lock().iter().cloned().collect()
    }

    async fn entries(&self) -> Vec<DeliveryEntry> {
        let vault = Arc::clone(&self.vault);
        match tokio::task::spawn_blocking(move || vault.host_bound()).await {
            Ok(Ok(entries)) => entries,
            Ok(Err(why)) => {
                tracing::warn!(%why, "could not list the vault's host-bound entries");
                Vec::new()
            }
            Err(join) => {
                tracing::warn!(error = %join, "listing the vault's host-bound entries stopped");
                Vec::new()
            }
        }
    }

    /// Set `secret` to `entry`'s value unless it holds it already;
    /// whether it holds it after.
    async fn sync_one(&self, secret: &str, entry: &DeliveryEntry) -> bool {
        let current = Synced {
            entry: entry.name.clone(),
            fingerprint: entry.fingerprint.clone(),
            hosts: entry.hosts.clone(),
        };
        if self.synced.lock().get(secret) == Some(&current) {
            return true;
        }
        let set = self.set(secret, entry).await;
        let mut failing = self.failing.lock();
        match set {
            Ok(()) => {
                failing.remove(&entry.name);
                self.synced.lock().insert(secret.to_string(), current);
                true
            }
            Err(why) => {
                tracing::warn!(entry = %entry.name, secret, %why, "could not deliver a vault entry to cloud machines");
                failing.insert(entry.name.clone());
                false
            }
        }
    }

    async fn set(&self, secret: &str, entry: &DeliveryEntry) -> Result<(), String> {
        let vault = Arc::clone(&self.vault);
        let name = entry.name.clone();
        let value = tokio::task::spawn_blocking(move || vault.value(&name))
            .await
            .map_err(|join| join.to_string())??;
        let host_secret = HostSecret {
            name: secret.to_string(),
            value,
            domains: entry.hosts.clone(),
            replace_in: vec!["headers".to_string()],
        };
        self.provider
            .set_secret(&host_secret)
            .await
            .map_err(|e| e.to_string())
    }

    async fn remove(&self, secret: &str, entry: &str) {
        match self.provider.remove_secret(secret).await {
            Ok(()) => {
                self.synced.lock().remove(secret);
                self.failing.lock().remove(entry);
                let (vault, name) = (Arc::clone(&self.vault), entry.to_string());
                // Only the audit row is lost if this task stops.
                let _ = tokio::task::spawn_blocking(move || vault.undelivered(&name)).await;
                tracing::info!(entry, secret, "vault entry taken back from cloud machines");
            }
            Err(err) => {
                tracing::warn!(entry, secret, error = %err, "could not remove a vault entry's secret; retrying on the next tick");
                self.failing.lock().insert(entry.to_string());
            }
        }
    }
}

#[cfg(test)]
mod tests;
