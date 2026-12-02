//! Reads: an entry's metadata, the list, the audit, and the two ways a
//! value leaves the vault: an integration's use, checked against the
//! entry's policy, and the user's reveal, confirmed by the typed name.
//! Both are audited; values aren't cached, so each opens one row.

use super::{decode_meta, stage_meta, Vault, META_PREFIX};
use crate::audit::{self, AuditAction, AuditEvent, AuditFilter};
use crate::entry::EntryMeta;
use crate::error::VaultError;
use crate::keyring;
use crate::name::EntryName;
use crate::policy::{DenyReason, Principal, RevealGrant, UseContext};
use crate::rows::{Batch, Family};
use crate::seal;
use crate::value::SecretValue;

impl Vault {
    /// The entry `name`'s metadata, if it exists.
    ///
    /// # Errors
    /// The store can't be read, or the row doesn't decode.
    pub fn entry(&self, name: &EntryName) -> Result<Option<EntryMeta>, VaultError> {
        self.read_meta(name)
    }

    /// Every entry's metadata, by name.
    ///
    /// # Errors
    /// The store can't be read, or a row doesn't decode.
    pub fn list(&self) -> Result<Vec<EntryMeta>, VaultError> {
        self.rows
            .scan(Family::Vault, META_PREFIX)?
            .iter()
            .map(|(key, bytes)| decode_meta(&String::from_utf8_lossy(key), bytes))
            .collect()
    }

    /// The audit events `filter` picks, newest first.
    ///
    /// # Errors
    /// The store can't be read, or a row doesn't decode.
    pub fn audit(&self, filter: &AuditFilter) -> Result<Vec<AuditEvent>, VaultError> {
        audit::read(self.rows.as_ref(), filter)
    }

    /// `name`'s value, for one call of `context`'s integration. Both
    /// parts of the entry's policy are checked; a refusal is audited as
    /// `deny`, a use as `use` (merged per minute).
    ///
    /// # Errors
    /// [`VaultError::NotFound`], [`VaultError::Denied`],
    /// [`VaultError::Tampered`] or [`VaultError::Unreadable`] for a value
    /// that doesn't belong to the entry, and store failures.
    pub fn use_secret(
        &self,
        name: &EntryName,
        context: &UseContext,
    ) -> Result<SecretValue, VaultError> {
        let _guard = self.lock();
        let principal = context.principal();
        let meta = self.require(name)?;
        if let Some(reason) = meta.policy.refuses(context) {
            return Err(self.deny(name, &principal, reason));
        }
        let value = self.open_value(&meta)?;
        self.audit_use(meta, &principal)?;
        Ok(value)
    }

    /// `name`'s value for the user to copy, when `grant` confirms the
    /// name. Audited as `reveal`, or `deny` when it doesn't confirm.
    ///
    /// # Errors
    /// [`VaultError::NotFound`], [`VaultError::Denied`], a value that
    /// doesn't open, and store failures.
    pub fn reveal(&self, name: &EntryName, grant: &RevealGrant) -> Result<SecretValue, VaultError> {
        let _guard = self.lock();
        let meta = self.require(name)?;
        if !grant.confirms(name) {
            return Err(self.deny(name, &Principal::User, DenyReason::NotConfirmed));
        }
        let value = self.open_value(&meta)?;
        let event = AuditEvent::new(
            AuditAction::Reveal,
            Some(name),
            &Principal::User,
            self.now_ms(),
        )
        .fingerprint(&meta.fingerprint);
        self.commit(Batch::default(), event)?;
        Ok(value)
    }

    /// Open `meta`'s value row under the vault key.
    pub(super) fn open_value(&self, meta: &EntryMeta) -> Result<SecretValue, VaultError> {
        let name = &meta.name;
        let key = keyring::current(self.rows.as_ref())?
            .ok_or_else(|| VaultError::MissingKey { name: name.clone() })?;
        let sealed = self
            .rows
            .get(Family::Vault, &seal::row_key(name))?
            .ok_or_else(|| VaultError::Tampered {
                name: name.clone(),
                what: "its value row is missing",
            })?;
        seal::open(&key, meta, &sealed)
    }

    /// Audit a use of `meta`, recording its last use when a new minute
    /// starts. The caller holds the lock.
    fn audit_use(&self, mut meta: EntryMeta, principal: &Principal) -> Result<(), VaultError> {
        if self.read_only {
            return Ok(());
        }
        let now = self.now_ms();
        let mut batch = Batch::default();
        let (event, new_minute) = self
            .audit
            .stage_use(&mut batch, &meta.name, principal, now)?;
        if new_minute {
            meta.last_used_ms = Some(now);
            stage_meta(&mut batch, &meta)?;
        }
        self.rows.write(batch)?;
        self.audit.committed(&event);
        Ok(())
    }
}
