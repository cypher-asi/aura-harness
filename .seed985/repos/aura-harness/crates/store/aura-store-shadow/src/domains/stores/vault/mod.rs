//! [`Vault`]: the hub's secrets vault (`aura-store-vault`), its `vault`
//! and `vault_audit` families copied as stored
//! (`docs/render-network-and-vault.md`, section 4, "Postgres").
//!
//! # Invariants
//!
//! - No value is opened here. `meta/` rows hold no secret; `val/` rows
//!   are still sealed under the vault key (VK) once the store key is
//!   taken off, so the sync, its buffers and verify only ever see sealed
//!   bytes, which the sync seals again before sending.
//! - The VK never leaves the device: `vk/` rows are skipped before they
//!   are read, so the key isn't even in memory here (D7). A copy is
//!   unreadable without the device's VK, and `rekey` makes every older
//!   copy, Postgres backups included, unreadable for good.
//! - A store opened without a key keeps its vault in memory and has no
//!   rows here.

use crate::domains::{Domain, LocalRow, Opening, Store};
use aura_db::Table;
use aura_store_db::{cf, RocksStore};
use std::sync::Arc;

/// Each entry's meta row and sealed value row, keyed as stored
/// (`meta/<name>`, `val/<name>`).
pub const VAULT_ENTRIES: Table = Table::new(28, "vault_entries");
/// The vault's audit events, keyed by their big-endian sequence number.
pub const VAULT_AUDIT: Table = Table::new(29, "vault_audit");

/// The store, as `super::ALL` lists it.
pub const STORE: Store = Store {
    name: "vault",
    tables: &[VAULT_ENTRIES, VAULT_AUDIT],
    open,
};

/// The prefix of the vault key's rows, which are never copied.
pub const KEY_PREFIX: &[u8] = b"vk/";

/// The vault of one local store.
pub struct Vault {
    store: Arc<RocksStore>,
}

impl Vault {
    /// The vault kept in `store`.
    #[must_use]
    pub const fn of_store(store: Arc<RocksStore>) -> Self {
        Self { store }
    }

    fn family(&self, family: &str, table: Table) -> Result<Vec<LocalRow>, String> {
        let rows = self
            .store
            .family_values_where(family, |key| !key.starts_with(KEY_PREFIX))
            .map_err(|e| format!("reading {family}: {e}"))?;
        Ok(rows
            .into_iter()
            .map(|(key, plain)| LocalRow { table, key, plain })
            .collect())
    }
}

impl Domain for Vault {
    fn name(&self) -> &'static str {
        STORE.name
    }

    fn tables(&self) -> &'static [Table] {
        STORE.tables
    }

    fn rows(&self) -> Result<Vec<LocalRow>, String> {
        let mut rows = self.family(cf::VAULT, VAULT_ENTRIES)?;
        rows.extend(self.family(cf::VAULT_AUDIT, VAULT_AUDIT)?);
        Ok(rows)
    }
}

fn open(at: &Opening<'_>) -> Arc<dyn Domain> {
    Arc::new(Vault::of_store(Arc::clone(at.store)))
}

#[cfg(test)]
mod tests;
