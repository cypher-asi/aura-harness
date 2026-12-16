//! Changes: create, rotate, update and delete. Each is one batch that
//! holds the meta row, the value row and the audit row, written under
//! the vault's lock. Only the user and the hub may make them.

use super::{meta_key, stage_meta, Vault, MAX_ENTRIES, META_PREFIX};
use crate::audit::{AuditAction, AuditEvent};
use crate::entry::{EntryMeta, NewMeta};
use crate::error::VaultError;
use crate::keyring::{self, VaultKey};
use crate::name::EntryName;
use crate::policy::{DenyReason, Principal};
use crate::rows::{Batch, Family};
use crate::seal;
use crate::value::SecretValue;

impl Vault {
    /// Create `name` holding `value`.
    ///
    /// # Errors
    /// [`VaultError::Denied`] for a principal that may not write,
    /// [`VaultError::Exists`], [`VaultError::Full`], a value or metadata
    /// breaking a limit, and store failures.
    pub fn put(
        &self,
        name: &EntryName,
        value: &SecretValue,
        meta: NewMeta,
        by: &Principal,
    ) -> Result<EntryMeta, VaultError> {
        let _guard = self.lock();
        self.check_writer(name, by)?;
        value.check(name)?;
        meta.check(name)?;
        if self.read_meta(name)?.is_some() {
            return Err(VaultError::Exists { name: name.clone() });
        }
        if self.rows.scan(Family::Vault, META_PREFIX)?.len() >= MAX_ENTRIES {
            return Err(VaultError::Full { limit: MAX_ENTRIES });
        }
        let mut batch = Batch::default();
        let key = self.key_or_new(&mut batch, name)?;
        let fingerprint = key.fingerprint(&value.fingerprint_input());
        let entry = EntryMeta::create(name, value, meta, fingerprint, self.now_ms());
        stage_entry(&mut batch, &key, &entry, value)?;
        let event = AuditEvent::new(AuditAction::Create, Some(name), by, entry.created_ms)
            .fingerprint(&entry.fingerprint);
        self.commit(batch, event)?;
        Ok(entry)
    }

    /// Replace `name`'s value with `value`, as its next version.
    ///
    /// # Errors
    /// [`VaultError::Denied`], [`VaultError::NotFound`], a value breaking
    /// a limit, and store failures.
    pub fn rotate(
        &self,
        name: &EntryName,
        value: &SecretValue,
        by: &Principal,
    ) -> Result<EntryMeta, VaultError> {
        let _guard = self.lock();
        self.check_writer(name, by)?;
        value.check(name)?;
        let old = self.require(name)?;
        let mut batch = Batch::default();
        let key = self.key_or_new(&mut batch, name)?;
        let fingerprint = key.fingerprint(&value.fingerprint_input());
        let entry = old.rotated(value, fingerprint, self.now_ms());
        stage_entry(&mut batch, &key, &entry, value)?;
        let mut event = AuditEvent::new(AuditAction::Rotate, Some(name), by, entry.updated_ms)
            .fingerprint(&entry.fingerprint);
        event.previous_fingerprint = Some(old.fingerprint);
        self.commit(batch, event)?;
        Ok(entry)
    }

    /// Change `name`'s label, policy, cloud delivery or expiry; its
    /// value stays. A `None` policy keeps the one it has.
    ///
    /// # Errors
    /// [`VaultError::Denied`], [`VaultError::NotFound`], metadata
    /// breaking a rule, and store failures.
    pub fn update(
        &self,
        name: &EntryName,
        meta: NewMeta,
        by: &Principal,
    ) -> Result<EntryMeta, VaultError> {
        let _guard = self.lock();
        self.check_writer(name, by)?;
        meta.check(name)?;
        let entry = self.require(name)?.updated(meta, self.now_ms());
        let mut batch = Batch::default();
        stage_meta(&mut batch, &entry)?;
        let event = AuditEvent::new(AuditAction::Update, Some(name), by, entry.updated_ms)
            .fingerprint(&entry.fingerprint);
        self.commit(batch, event)?;
        Ok(entry)
    }

    /// Delete `name`; whether it existed.
    ///
    /// # Errors
    /// [`VaultError::Denied`] and store failures.
    pub fn delete(&self, name: &EntryName, by: &Principal) -> Result<bool, VaultError> {
        let _guard = self.lock();
        self.check_writer(name, by)?;
        let Some(old) = self.read_meta(name)? else {
            return Ok(false);
        };
        let mut batch = Batch::default();
        batch.delete(Family::Vault, meta_key(name));
        batch.delete(Family::Vault, seal::row_key(name));
        let event = AuditEvent::new(AuditAction::Delete, Some(name), by, self.now_ms())
            .fingerprint(&old.fingerprint);
        self.commit(batch, event)?;
        Ok(true)
    }

    /// Refuse, and audit, a principal that may not write. The caller
    /// holds the lock.
    fn check_writer(&self, name: &EntryName, by: &Principal) -> Result<(), VaultError> {
        if by.may_write() {
            Ok(())
        } else {
            Err(self.deny(name, by, DenyReason::ReadOnly))
        }
    }

    /// The vault key, or a new one staged into `batch` on first use.
    /// Entries without a key are [`VaultError::MissingKey`], never a new
    /// key, which would leave them unreadable without saying so.
    fn key_or_new(&self, batch: &mut Batch, name: &EntryName) -> Result<VaultKey, VaultError> {
        if let Some(key) = keyring::current(self.rows.as_ref())? {
            return Ok(key);
        }
        if self.rows.scan(Family::Vault, META_PREFIX)?.is_empty() {
            Ok(keyring::stage_new(batch, 1))
        } else {
            Err(VaultError::MissingKey { name: name.clone() })
        }
    }
}

/// Stage `entry`'s meta row and `value` sealed as its value row.
pub(super) fn stage_entry(
    batch: &mut Batch,
    key: &VaultKey,
    entry: &EntryMeta,
    value: &SecretValue,
) -> Result<(), VaultError> {
    stage_meta(batch, entry)?;
    let sealed = seal::seal(key, &entry.name, entry.version, value)?;
    batch.put(Family::Vault, seal::row_key(&entry.name), sealed);
    Ok(())
}
