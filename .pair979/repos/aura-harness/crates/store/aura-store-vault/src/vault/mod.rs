//! [`Vault`]: the hub's secrets, their policy and their audit.
//!
//! The operations are split by concern: changes in `write.rs`, uses and
//! reads in `read.rs`, `rekey` and pruning in `rekey.rs`.

mod deliver;
mod read;
mod refuse;
mod rekey;
mod write;

#[cfg(test)]
mod tests;

pub use rekey::RekeyStats;

use crate::audit::{AuditEvent, AuditLog};
use crate::clock::Clock;
use crate::entry::EntryMeta;
use crate::error::VaultError;
use crate::name::EntryName;
use crate::policy::{DenyReason, Principal};
use crate::rows::{Batch, Family, MemoryRows, RocksRows, Rows};
use aura_store_db::RocksStore;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use tracing::warn;
use zeroize::Zeroizing;

/// The most entries a vault holds.
pub const MAX_ENTRIES: usize = 1000;

/// The prefix of meta rows.
const META_PREFIX: &[u8] = b"meta/";

fn meta_key(name: &EntryName) -> Vec<u8> {
    format!("meta/{name}").into_bytes()
}

/// The vault. Its calls do blocking IO; run them off the async threads
/// (`spawn_blocking`). Open one per store and share it: the write lock
/// that keeps a change and its audit row together is per vault.
pub struct Vault {
    rows: Box<dyn Rows>,
    clock: Arc<dyn Clock>,
    audit: AuditLog,
    /// Held across each change's reads and its write, uses included.
    write_lock: Mutex<()>,
    /// Opened over a store this process may not write (a RocksDB
    /// secondary): changes are refused, and uses aren't audited.
    read_only: bool,
}

impl std::fmt::Debug for Vault {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Vault")
            .field("persistent", &self.is_persistent())
            .finish_non_exhaustive()
    }
}

impl Vault {
    /// The vault in `store`, pruning audit rows past retention. A store
    /// opened without a key gets a vault in memory for the session, with
    /// a warning, so no vault row is ever written in plain text.
    ///
    /// # Errors
    /// The store can't be read, or a row doesn't decode.
    pub fn open(store: &RocksStore, clock: Arc<dyn Clock>) -> Result<Self, VaultError> {
        let Some(rows) = RocksRows::for_store(store) else {
            warn!("the store isn't encrypted; keeping the vault in memory for this session");
            return Ok(Self::in_memory(clock));
        };
        let vault = Self {
            audit: AuditLog::open(&rows)?,
            rows: Box::new(rows),
            clock,
            write_lock: Mutex::new(()),
            read_only: false,
        };
        vault.prune_audit()?;
        Ok(vault)
    }

    /// The vault in `store` for reading only, beside the process that
    /// writes it (`store` a RocksDB secondary, as `aura cloud status`
    /// opens it). Every change is [`VaultError::ReadOnly`]; uses still
    /// check the policy but aren't audited, since nothing can be written.
    /// A store without a key has no vault rows: an empty vault.
    ///
    /// # Errors
    /// The store can't be read.
    pub fn open_read_only(store: &RocksStore, clock: Arc<dyn Clock>) -> Result<Self, VaultError> {
        let Some(rows) = RocksRows::for_store(store) else {
            let mut vault = Self::in_memory(clock);
            vault.read_only = true;
            return Ok(vault);
        };
        Ok(Self {
            audit: AuditLog::open(&rows)?,
            rows: Box::new(rows),
            clock,
            write_lock: Mutex::new(()),
            read_only: true,
        })
    }

    /// A vault kept in memory only.
    #[must_use]
    pub fn in_memory(clock: Arc<dyn Clock>) -> Self {
        Self::with_rows(Box::<MemoryRows>::default(), clock)
    }

    /// A vault over fresh `rows`.
    fn with_rows(rows: Box<dyn Rows>, clock: Arc<dyn Clock>) -> Self {
        Self {
            rows,
            clock,
            audit: AuditLog::fresh(),
            write_lock: Mutex::new(()),
            read_only: false,
        }
    }

    /// Whether its entries outlive the process.
    #[must_use]
    pub fn is_persistent(&self) -> bool {
        self.rows.is_persistent()
    }

    fn lock(&self) -> MutexGuard<'_, ()> {
        // Guards `()`: nothing to repair after a poisoning panic, and a
        // batch is all-or-nothing.
        self.write_lock
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
    }

    fn now_ms(&self) -> u64 {
        self.clock.now_ms()
    }

    /// The entry `name`'s metadata, if it exists.
    fn read_meta(&self, name: &EntryName) -> Result<Option<EntryMeta>, VaultError> {
        self.rows
            .get(Family::Vault, &meta_key(name))?
            .map(|bytes| decode_meta(name.as_str(), &bytes))
            .transpose()
    }

    /// The entry `name`'s metadata.
    fn require(&self, name: &EntryName) -> Result<EntryMeta, VaultError> {
        self.read_meta(name)?
            .ok_or_else(|| VaultError::NotFound { name: name.clone() })
    }

    /// Write `batch` with `event` in it. The caller holds the lock.
    fn commit(&self, mut batch: Batch, event: AuditEvent) -> Result<AuditEvent, VaultError> {
        if self.read_only {
            return Err(VaultError::ReadOnly);
        }
        let event = self.audit.stage(&mut batch, event)?;
        self.rows.write(batch)?;
        self.audit.committed(&event);
        Ok(event)
    }

    /// Audit a refusal and return its error. The caller holds the lock.
    fn deny(&self, name: &EntryName, principal: &Principal, reason: DenyReason) -> VaultError {
        let mut event = AuditEvent::new(
            crate::audit::AuditAction::Deny,
            Some(name),
            principal,
            self.now_ms(),
        );
        event.reason = Some(reason);
        if self.read_only {
            // Nothing can be written; the refusal stands.
        } else if let Err(error) = self.commit(Batch::default(), event) {
            // The refusal stands either way; the caller gets `Denied`.
            warn!(entry = %name, %error, "couldn't audit a refused vault call");
        }
        VaultError::Denied {
            name: name.clone(),
            principal: principal.clone(),
            reason,
        }
    }
}

fn encode_meta(meta: &EntryMeta) -> Result<Zeroizing<Vec<u8>>, VaultError> {
    serde_json::to_vec(meta)
        .map(Zeroizing::new)
        .map_err(|e| VaultError::corrupt(format!("meta/{}", meta.name), &e))
}

fn decode_meta(name: &str, bytes: &[u8]) -> Result<EntryMeta, VaultError> {
    serde_json::from_slice(bytes).map_err(|e| VaultError::corrupt(format!("meta/{name}"), &e))
}

/// Stage `meta`'s row.
fn stage_meta(batch: &mut Batch, meta: &EntryMeta) -> Result<(), VaultError> {
    batch.put(Family::Vault, meta_key(&meta.name), encode_meta(meta)?);
    Ok(())
}
