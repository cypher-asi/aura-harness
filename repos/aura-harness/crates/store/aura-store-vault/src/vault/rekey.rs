//! `rekey`, which shreds every old copy of every value, and pruning the
//! audit past retention.

use super::write::stage_entry;
use super::Vault;
use crate::audit::{self, AuditAction, AuditEvent, AUDIT_RETENTION_MS};
use crate::error::VaultError;
use crate::keyring;
use crate::policy::{DenyReason, Principal};
use crate::rows::{Batch, Family};

/// What a `rekey` did.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct RekeyStats {
    /// Values sealed again under the new key.
    pub entries: usize,
    /// The new key's version.
    pub key_version: u64,
}

impl Vault {
    /// Make a new vault key, seal every value again under it and delete
    /// the old key, in one batch. Every older copy of a value (Postgres
    /// rows and backups, disk snapshots) was sealed under a key that no
    /// longer exists, so it can't be opened from then on. Fingerprints
    /// change with the key.
    ///
    /// # Errors
    /// [`VaultError::NotAllowed`] for a principal that may not write; a
    /// value that doesn't open stops it with nothing changed; store
    /// failures.
    pub fn rekey(&self, by: &Principal) -> Result<RekeyStats, VaultError> {
        let _guard = self.lock();
        if !by.may_write() {
            let mut event = AuditEvent::new(AuditAction::Deny, None, by, self.now_ms());
            event.reason = Some(DenyReason::ReadOnly);
            self.commit(Batch::default(), event)?;
            return Err(VaultError::NotAllowed {
                principal: by.clone(),
                action: "rekey the vault",
            });
        }
        let old = keyring::current(self.rows.as_ref())?;
        let mut batch = Batch::default();
        let new_version = old.as_ref().map_or(1, |key| key.version + 1);
        let new_key = keyring::stage_new(&mut batch, new_version);
        let entries = self.list()?;
        for mut meta in entries.iter().cloned() {
            let value = self.open_value(&meta)?;
            meta.fingerprint = new_key.fingerprint(&value.fingerprint_input());
            stage_entry(&mut batch, &new_key, &meta, &value)?;
        }
        if let Some(old) = old {
            batch.delete(Family::Vault, keyring::row_key(old.version));
        }
        self.commit(
            batch,
            AuditEvent::new(AuditAction::Rekey, None, by, self.now_ms()),
        )?;
        Ok(RekeyStats {
            entries: entries.len(),
            key_version: new_version,
        })
    }

    /// Delete audit rows older than 90 days; how many. Runs when the
    /// vault opens; call it once a day after that.
    ///
    /// # Errors
    /// The store can't be read or written, or a row doesn't decode.
    pub fn prune_audit(&self) -> Result<usize, VaultError> {
        if self.read_only {
            return Ok(0);
        }
        let _guard = self.lock();
        let cutoff = self.now_ms().saturating_sub(AUDIT_RETENTION_MS);
        let mut batch = Batch::default();
        let pruned = audit::stage_prune(self.rows.as_ref(), &mut batch, cutoff)?;
        if pruned > 0 {
            self.rows.write(batch)?;
        }
        Ok(pruned)
    }
}
