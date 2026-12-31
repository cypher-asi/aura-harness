//! The macOS Keychain and Windows Credential Manager, through `keyring`.
//!
//! Neither opens a prompt a call would wait on the way the Secret
//! Service can, but the calls still run on the keyring thread with its
//! time limit.

use super::{Backend, KeyringError, KEYRING_SERVICE};
use std::time::Duration;

pub(super) fn backend() -> Box<dyn Backend> {
    #[cfg(windows)]
    let backend = super::windows_plans::PlanStore(NativeBackend);
    #[cfg(not(windows))]
    let backend = NativeBackend;
    Box::new(backend)
}

struct NativeBackend;

impl Backend for NativeBackend {
    fn read(&mut self, user: &str) -> Result<Option<String>, KeyringError> {
        match entry(user)?.get_password() {
            Ok(secret) => Ok(Some(secret)),
            Err(keyring::Error::NoEntry) => Ok(None),
            Err(e) => Err(classify(e)),
        }
    }

    fn save(&mut self, user: &str, secret: &str) -> Result<(), KeyringError> {
        entry(user)?.set_password(secret).map_err(classify)
    }

    fn delete(&mut self, user: &str) -> Result<(), KeyringError> {
        match entry(user)?.delete_credential() {
            Ok(()) | Err(keyring::Error::NoEntry) => Ok(()),
            Err(e) => Err(classify(e)),
        }
    }

    /// The Keychain and Credential Manager open with the user's login
    /// and ask for nothing a call would wait on: nothing to unlock.
    fn unlock(&mut self, _limit: Duration) -> Result<(), KeyringError> {
        Ok(())
    }
}

fn entry(user: &str) -> Result<keyring::Entry, KeyringError> {
    keyring::Entry::new(KEYRING_SERVICE, user).map_err(classify)
}

fn classify(e: keyring::Error) -> KeyringError {
    match e {
        keyring::Error::NoStorageAccess(_) => KeyringError::NoStorage(e.to_string()),
        other => KeyringError::Failed(other.to_string()),
    }
}
