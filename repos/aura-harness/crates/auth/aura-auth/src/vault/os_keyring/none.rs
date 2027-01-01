//! The backend of a platform aura has no keyring support for: every call
//! answers that there is no keyring, so secrets live in the fallback file.

use super::{Backend, KeyringError};
use std::time::Duration;

pub(super) fn backend() -> Box<dyn Backend> {
    Box::new(NoKeyring)
}

struct NoKeyring;

impl Backend for NoKeyring {
    fn read(&mut self, _user: &str) -> Result<Option<String>, KeyringError> {
        Err(no_keyring())
    }

    fn save(&mut self, _user: &str, _secret: &str) -> Result<(), KeyringError> {
        Err(no_keyring())
    }

    fn delete(&mut self, _user: &str) -> Result<(), KeyringError> {
        // This platform has no backend, so the entry is absent by definition.
        Ok(())
    }

    fn unlock(&mut self, _limit: Duration) -> Result<(), KeyringError> {
        Err(no_keyring())
    }
}

fn no_keyring() -> KeyringError {
    KeyringError::NoStorage("aura has no keyring support on this platform".into())
}
