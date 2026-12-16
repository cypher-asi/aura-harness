//! Where this process keeps integration credentials.
//!
//! - **The vault** (`aura-store-vault`) in the local store, when the
//!   store is sealed: each credential is the entry `integration.<id>`,
//!   and an agent's tool call reads it through the entry's policy. On the
//!   first start with a vault, `integrations/secrets.sealed` is moved in
//!   (copied, read back and compared, then renamed
//!   `secrets.sealed.migrated`). If that fails, the file stays and is
//!   used for this session, and the next start retries.
//! - **The sealed file** under the local store's key, when there is no
//!   sealed store (or the move failed).
//! - **Memory**, for the session, when not even the key can be had. Never
//!   plain text.
//!
//! Outside a session (`aura cloud status`), the vault is read through a
//! RocksDB secondary beside the running app, read-only.

use aura_engine_integrations::{
    migrate_sealed_file, IntegrationError, IntegrationId, MemorySecrets, Reader, SealedSecrets,
    Secret, SecretStore, VaultSecrets,
};
use aura_store_db::RocksStore;
use aura_store_vault::{SystemClock, Vault};
use std::path::Path;
use std::sync::Arc;
use tracing::{info, warn};

/// Where credentials are kept, and the vault the VAULT screen shows when
/// the store is sealed.
pub(super) struct Stores {
    /// What integrations read their credentials through
    pub secrets: Arc<dyn SecretStore>,
    /// The sealed store's vault, if it has one
    pub vault: Option<Arc<Vault>>,
}

/// The credentials of `data_dir`, whose integrations file would be
/// `path`, in `store`'s vault when it has one.
pub(super) fn secret_store(data_dir: &Path, path: &Path, store: Option<&RocksStore>) -> Stores {
    let file = sealed_file(data_dir, path);
    if let Some(store) = store {
        match in_vault(store, file.as_ref()) {
            Ok(Some(vault)) => {
                return Stores {
                    secrets: Arc::new(VaultSecrets::new(Arc::clone(&vault))),
                    vault: Some(vault),
                }
            }
            Ok(None) => {}
            Err(why) => {
                warn!(%why, "Could not move integration credentials into the vault; using the file");
            }
        }
    }
    let secrets: Arc<dyn SecretStore> = match file {
        Some(file) => Arc::new(file),
        None => {
            warn!("No key to seal integration credentials; keeping them for this session only");
            Arc::new(MemorySecrets::default())
        }
    };
    Stores {
        secrets,
        vault: None,
    }
}

/// The sealed file under the local store's key, if the key can be had.
fn sealed_file(data_dir: &Path, path: &Path) -> Option<SealedSecrets> {
    // The local store made its key when it opened; only read it here.
    let key = crate::local_store::KeySource::for_data_dir(data_dir).and_then(|source| {
        source
            .load()?
            .ok_or_else(|| crate::local_store::LocalStoreError::Key {
                location: source.describe(),
                detail: "no key yet".to_string(),
            })
    });
    match key {
        Ok(key) => Some(SealedSecrets::new(path.to_path_buf(), &key)),
        Err(why) => {
            warn!(%why, "No key for the integrations' sealed file");
            None
        }
    }
}

/// The vault of `store` with `file` moved into it; `None` when the
/// store isn't sealed, so the vault would only be in memory.
fn in_vault(
    store: &RocksStore,
    file: Option<&SealedSecrets>,
) -> Result<Option<Arc<Vault>>, IntegrationError> {
    let vault = Vault::open(store, Arc::new(SystemClock))
        .map_err(|e| IntegrationError::Store(e.to_string()))?;
    if !vault.is_persistent() {
        return Ok(None);
    }
    if let Some(file) = file {
        let moved = migrate_sealed_file(file, &vault)?;
        if moved > 0 {
            info!(moved, "Integration credentials are in the vault now");
        }
    }
    Ok(Some(Arc::new(vault)))
}

/// For a reader outside the session: the sealed file while it hasn't
/// moved, else the vault read through a secondary of the local store.
pub(super) fn read_only_store(data_dir: &Path, path: &Path) -> Arc<dyn SecretStore> {
    if path.exists() {
        if let Some(file) = sealed_file(data_dir, path) {
            return Arc::new(file);
        }
    }
    match ReadOnlyVault::open(data_dir) {
        Ok(vault) => Arc::new(vault),
        Err(why) => {
            warn!(%why, "Could not read the vault; no stored integration credentials");
            Arc::new(MemorySecrets::default())
        }
    }
}

/// The vault read through a RocksDB secondary, and the scratch folder
/// its log goes to, which lives as long as it does.
struct ReadOnlyVault {
    secrets: VaultSecrets,
    _scratch: tempfile::TempDir,
}

impl ReadOnlyVault {
    fn open(data_dir: &Path) -> anyhow::Result<Self> {
        let scratch = tempfile::tempdir()?;
        let keys = crate::local_store::KeySource::existing(data_dir)?;
        let db_path = data_dir.join("db");
        let store =
            crate::local_store::open_secondary(data_dir, &db_path, scratch.path(), keys.as_ref())?;
        let vault = Vault::open_read_only(&store, Arc::new(SystemClock))?;
        Ok(Self {
            secrets: VaultSecrets::new(Arc::new(vault)),
            _scratch: scratch,
        })
    }
}

impl SecretStore for ReadOnlyVault {
    fn get(&self, id: &IntegrationId) -> Result<Option<Secret>, IntegrationError> {
        self.secrets.get(id)
    }

    fn get_for(
        &self,
        id: &IntegrationId,
        reader: &Reader,
    ) -> Result<Option<Secret>, IntegrationError> {
        self.secrets.get_for(id, reader)
    }

    fn has(&self, id: &IntegrationId) -> Result<bool, IntegrationError> {
        self.secrets.has(id)
    }

    fn put(&self, id: &IntegrationId, secret: &Secret) -> Result<(), IntegrationError> {
        self.secrets.put(id, secret)
    }

    fn remove(&self, id: &IntegrationId) -> Result<bool, IntegrationError> {
        self.secrets.remove(id)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use aura_engine_integrations::MIGRATED_FILE;
    use aura_store_db::SealCipher;

    fn file_with_github(dir: &Path) -> SealedSecrets {
        let file = SealedSecrets::new(dir.join("secrets.sealed"), &[5; 32]);
        let github = IntegrationId::new("github").unwrap();
        file.put(&github, &Secret::new("ghp_moved")).unwrap();
        file
    }

    #[test]
    fn a_sealed_store_takes_the_file_into_its_vault() {
        let dir = tempfile::tempdir().unwrap();
        let file = file_with_github(dir.path());
        let cipher = Arc::new(SealCipher::new(&[6; 32]));
        let store = RocksStore::open_sealed(dir.path().join("db"), false, Some(cipher)).unwrap();
        let vault = in_vault(&store, Some(&file)).unwrap().unwrap();
        let secrets = VaultSecrets::new(vault);
        assert!(dir.path().join(MIGRATED_FILE).exists());
        let github = IntegrationId::new("github").unwrap();
        assert_eq!(secrets.get(&github).unwrap().unwrap().expose(), "ghp_moved");
    }

    #[test]
    fn an_unsealed_store_keeps_the_file() {
        let dir = tempfile::tempdir().unwrap();
        let file = file_with_github(dir.path());
        let store = RocksStore::open(dir.path().join("db"), false).unwrap();
        assert!(in_vault(&store, Some(&file)).unwrap().is_none());
        assert!(file.path().exists());
    }
}
