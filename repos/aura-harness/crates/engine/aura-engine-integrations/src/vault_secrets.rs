//! [`VaultSecrets`]: integrations' credentials in the hub's vault
//! (`aura-store-vault`), each as the entry `integration.<id>`, and
//! [`migrate_sealed_file`], which moves `secrets.sealed` into it.
//!
//! ## Invariants
//!
//! - An agent's tool call reads its integration's credential through
//!   the entry's policy ([`Reader::Agent`]); a refusal is
//!   [`IntegrationError::Denied`] and is audited by the vault.
//! - The user's Connect stores a new entry or rotates the one there;
//!   Disconnect deletes it. No credential is logged or put in an error.
//! - The migration copies, reads every entry back and compares, and only
//!   then renames the file to [`MIGRATED_FILE`]. A failure leaves the
//!   file where it was, so nothing is lost and the next start retries.

use crate::error::IntegrationError;
use crate::id::IntegrationId;
use crate::secret::{Reader, Refusal, SealedSecrets, Secret, SecretStore, MIGRATED_FILE};
use aura_store_vault::{
    DenyReason, EntryName, NewMeta, Principal, SecretValue, UseContext, Vault, VaultError,
};
use std::sync::Arc;
use tracing::info;

/// Credentials kept in the vault. Calls are blocking; the registry runs
/// them off the async threads.
pub struct VaultSecrets {
    vault: Arc<Vault>,
}

impl VaultSecrets {
    /// Credentials in `vault`.
    #[must_use]
    pub const fn new(vault: Arc<Vault>) -> Self {
        Self { vault }
    }

    /// The vault they are kept in.
    #[must_use]
    pub const fn vault(&self) -> &Arc<Vault> {
        &self.vault
    }
}

fn entry_name(id: &str) -> Result<EntryName, IntegrationError> {
    EntryName::integration(id).map_err(|e| store_error(&e))
}

fn store_error(error: &VaultError) -> IntegrationError {
    IntegrationError::Store(error.to_string())
}

fn use_context(id: &IntegrationId, reader: &Reader) -> UseContext {
    match reader {
        Reader::User => UseContext::for_user(id.as_str()),
        Reader::Agent { agent, channel } => {
            UseContext::for_agent(id.as_str(), agent, channel.as_deref())
        }
        Reader::CloudAgent { agent } => {
            UseContext::for_agent(id.as_str(), agent, None).from_cloud()
        }
    }
}

impl SecretStore for VaultSecrets {
    fn get(&self, id: &IntegrationId) -> Result<Option<Secret>, IntegrationError> {
        self.get_for(id, &Reader::User)
    }

    fn get_for(
        &self,
        id: &IntegrationId,
        reader: &Reader,
    ) -> Result<Option<Secret>, IntegrationError> {
        let name = entry_name(id.as_str())?;
        match self.vault.use_secret(&name, &use_context(id, reader)) {
            Ok(value) => Ok(Some(match value.username() {
                Some(username) => Secret::login(username, value.expose()),
                None => Secret::new(value.expose()),
            })),
            Err(VaultError::NotFound { .. }) => Ok(None),
            Err(VaultError::Denied { .. }) => Err(IntegrationError::Denied { id: id.clone() }),
            Err(error) => Err(store_error(&error)),
        }
    }

    fn note_refused(&self, id: &IntegrationId, reader: &Reader, why: Refusal) {
        let Ok(name) = entry_name(id.as_str()) else {
            return;
        };
        let reason = match why {
            Refusal::Access => DenyReason::Agent,
            Refusal::NotForCloud => DenyReason::NotForCloud,
        };
        // The vault writes the `deny` row; its error is the refusal the
        // registry already returns.
        let _ = self.vault.refuse(&name, &use_context(id, reader), reason);
    }

    fn has(&self, id: &IntegrationId) -> Result<bool, IntegrationError> {
        let name = entry_name(id.as_str())?;
        Ok(self
            .vault
            .entry(&name)
            .map_err(|e| store_error(&e))?
            .is_some())
    }

    fn put(&self, id: &IntegrationId, secret: &Secret) -> Result<(), IntegrationError> {
        let name = entry_name(id.as_str())?;
        let value = match secret.username() {
            Some(username) => SecretValue::login(username, secret.expose()),
            None => SecretValue::api_key(secret.expose()),
        };
        let stored = if self
            .vault
            .entry(&name)
            .map_err(|e| store_error(&e))?
            .is_some()
        {
            self.vault.rotate(&name, &value, &Principal::User)
        } else {
            self.vault
                .put(&name, &value, NewMeta::default(), &Principal::User)
        };
        stored.map(drop).map_err(|e| store_error(&e))
    }

    fn remove(&self, id: &IntegrationId) -> Result<bool, IntegrationError> {
        let name = entry_name(id.as_str())?;
        self.vault
            .delete(&name, &Principal::User)
            .map_err(|e| store_error(&e))
    }
}

/// Move the credentials of `file` into `vault`: write each entry an
/// entry doesn't already hold (the vault's wins), read each back and
/// compare, then rename the file to [`MIGRATED_FILE`]. Returns how many
/// moved. No file is nothing to do.
///
/// # Errors
/// The file can't be read, an entry can't be written, one reads back
/// different, or the rename fails. The file stays where it was then.
pub fn migrate_sealed_file(file: &SealedSecrets, vault: &Vault) -> Result<usize, IntegrationError> {
    if !file.path().exists() {
        return Ok(0);
    }
    let mut moved = Vec::new();
    for (id, secret) in file.entries()? {
        let name = entry_name(&id)?;
        if vault.entry(&name).map_err(|e| store_error(&e))?.is_some() {
            info!(entry = %name, "the vault already holds this credential; keeping the vault's");
            continue;
        }
        let value = SecretValue::api_key(secret.expose());
        vault
            .put(&name, &value, NewMeta::default(), &Principal::Hub)
            .map_err(|e| store_error(&e))?;
        moved.push((id, name, secret));
    }
    for (id, name, secret) in &moved {
        let back = vault
            .use_secret(name, &UseContext::for_user(id))
            .map_err(|e| store_error(&e))?;
        if back.expose() != secret.expose() {
            return Err(IntegrationError::Store(format!(
                "`{name}` read back from the vault differs from {}; the file was kept",
                file.path().display()
            )));
        }
    }
    let migrated = file.path().with_file_name(MIGRATED_FILE);
    std::fs::rename(file.path(), &migrated).map_err(|e| {
        IntegrationError::Store(format!(
            "renaming {} to {}: {e}",
            file.path().display(),
            migrated.display()
        ))
    })?;
    info!(
        moved = moved.len(),
        "integration credentials moved into the vault"
    );
    Ok(moved.len())
}

#[cfg(test)]
mod tests;
