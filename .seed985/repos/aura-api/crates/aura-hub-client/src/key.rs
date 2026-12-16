//! [`HubKey`]: the Ed25519 key pair a hub makes for itself.
//!
//! The private half is a 32-byte seed in a file of its own, readable by
//! the hub's user alone (`0600`), made once at activation and never
//! sent anywhere. aura-api holds only the public half, through the grant.

use crate::jose::{self, Jwk};
use crate::HubApiError;
use ed25519_dalek::SigningKey;
use std::fmt;
use std::io::Write;
use std::path::Path;

/// A hub's own key pair.
pub struct HubKey {
    signing: SigningKey,
}

impl fmt::Debug for HubKey {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("HubKey")
            .field("jkt", &self.thumbprint())
            .finish_non_exhaustive()
    }
}

impl HubKey {
    /// The key from its seed.
    #[must_use]
    pub fn from_seed(seed: &[u8; 32]) -> Self {
        Self {
            signing: SigningKey::from_bytes(seed),
        }
    }

    /// Write a new key from `seed` to `path`, which must not exist yet,
    /// readable by its owner alone.
    ///
    /// # Errors
    /// [`HubApiError::Key`] when the file exists or can't be written.
    pub fn create(path: &Path, seed: &[u8; 32]) -> Result<Self, HubApiError> {
        let mut options = std::fs::OpenOptions::new();
        options.write(true).create_new(true);
        #[cfg(unix)]
        {
            use std::os::unix::fs::OpenOptionsExt;
            options.mode(0o600);
        }
        let mut file = options
            .open(path)
            .map_err(|e| key_error("making", path, &e))?;
        file.write_all(seed)
            .and_then(|()| file.sync_all())
            .map_err(|e| key_error("writing", path, &e))?;
        Ok(Self::from_seed(seed))
    }

    /// The key kept at `path`. On Unix, a file others may read is refused.
    ///
    /// # Errors
    /// [`HubApiError::Key`] when it can't be read, isn't 32 bytes, or is
    /// open to others.
    pub fn load(path: &Path) -> Result<Self, HubApiError> {
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let mode = std::fs::metadata(path)
                .map_err(|e| key_error("reading", path, &e))?
                .permissions()
                .mode();
            if mode & 0o077 != 0 {
                return Err(HubApiError::Key(format!(
                    "{} is open to other users; it must be 0600",
                    path.display()
                )));
            }
        }
        let bytes = std::fs::read(path).map_err(|e| key_error("reading", path, &e))?;
        let seed: [u8; 32] = bytes
            .try_into()
            .map_err(|_| HubApiError::Key(format!("{} is not a 32-byte key", path.display())))?;
        Ok(Self::from_seed(&seed))
    }

    /// Its public half, as the grant takes it.
    #[must_use]
    pub fn jwk(&self) -> Jwk {
        Jwk::of(&self.signing.verifying_key())
    }

    /// The RFC 7638 thumbprint of its public half: the grant's `jkt`.
    #[must_use]
    pub fn thumbprint(&self) -> String {
        jose::thumbprint(&self.signing.verifying_key())
    }

    /// `claims` signed under `header`.
    pub(crate) fn sign(&self, header: &serde_json::Value, claims: &serde_json::Value) -> String {
        jose::sign(&self.signing, header, claims)
    }
}

fn key_error(doing: &str, path: &Path, error: &std::io::Error) -> HubApiError {
    HubApiError::Key(format!("{doing} {}: {error}", path.display()))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_key_is_made_once_owner_only_and_read_back() {
        let dir = std::env::temp_dir().join(format!("aura-hub-key-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("hub.key");
        let _ = std::fs::remove_file(&path);
        let made = HubKey::create(&path, &[3; 32]).unwrap();
        assert!(
            HubKey::create(&path, &[4; 32]).is_err(),
            "never overwritten"
        );
        let read = HubKey::load(&path).unwrap();
        assert_eq!(read.thumbprint(), made.thumbprint());
        assert!(!format!("{read:?}").contains("[3"));
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o644)).unwrap();
            assert!(HubKey::load(&path).is_err(), "open to others");
        }
        std::fs::remove_dir_all(&dir).unwrap();
    }
}
