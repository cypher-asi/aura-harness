//! One named secret in the OS keychain, for other crates.
//!
//! A public face on the vault's [`SecretSlot`]: the same keychain
//! service (`aura`), the same owner-only fallback file when no keychain
//! backend exists, and the same WARN when it falls back.

use crate::error::AuthError;
use crate::vault::{Keyring, SecretSlot};
use std::path::PathBuf;

/// A secret stored in the OS keychain under `aura/<user>`, with a
/// `0600` fallback file for machines without a keychain.
#[derive(Debug, Clone)]
pub struct KeychainSecret {
    slot: SecretSlot,
}

impl KeychainSecret {
    /// The secret kept as keychain entry `aura/<user>`, or in
    /// `fallback_file` when the keychain is unavailable.
    #[must_use]
    pub fn new(user: impl Into<String>, fallback_file: PathBuf) -> Self {
        Self::in_keyring(Keyring::system(), user, fallback_file)
    }

    /// [`Self::new`] in `keyring`.
    pub(crate) fn in_keyring(
        keyring: Keyring,
        user: impl Into<String>,
        fallback_file: PathBuf,
    ) -> Self {
        Self {
            slot: SecretSlot::keyring(keyring, user, fallback_file),
        }
    }

    /// The stored secret; `None` when neither the keychain nor the
    /// fallback file holds it. On a machine with no keychain backend
    /// only the fallback file is consulted. Never opens an unlock prompt.
    ///
    /// # Errors
    /// [`AuthError::KeyringLocked`] when the keychain is locked, and
    /// [`AuthError::CredentialKeyring`] when it is gone or did not answer
    /// in time, and the fallback file is empty, so whether a secret
    /// exists is unknown. Never `Ok(None)` for that: a caller may create
    /// a new secret on `None`.
    pub fn read(&self) -> Result<Option<String>, AuthError> {
        self.slot.read_answered()
    }

    /// Store `secret`, replacing any kept before.
    ///
    /// # Errors
    /// Unexpected keychain failures, and fallback file write failures.
    pub fn save(&self, secret: &str) -> Result<(), AuthError> {
        self.slot.save(secret)
    }

    /// Unlock the keychain this secret is in, showing the OS unlock
    /// prompt. Blocks for up to a minute, on the keyring thread; call it
    /// off the async runtime, and only for a person's explicit unlock
    /// action.
    ///
    /// # Errors
    /// [`AuthError::KeyringLocked`] when the prompt was dismissed or not
    /// answered in time; [`AuthError::CredentialKeyring`] for other
    /// keychain failures.
    pub fn unlock_keyring(&self) -> Result<(), AuthError> {
        self.slot.unlock_keyring()
    }
}

/// Unlock the OS keychain, showing its unlock prompt, as
/// [`KeychainSecret::unlock_keyring`] does: for a person's explicit
/// unlock action only.
///
/// # Errors
/// As [`KeychainSecret::unlock_keyring`].
pub fn unlock_keyring() -> Result<(), AuthError> {
    crate::vault::unlock(&Keyring::system())
}
