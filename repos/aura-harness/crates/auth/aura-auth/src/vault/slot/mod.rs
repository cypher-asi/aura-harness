//! One secret in the OS credential store, with a file-based fallback.
//!
//! Secrets live in the platform credential store — DPAPI on Windows,
//! the Keychain on macOS, and the Secret Service (gnome-keyring /
//! KWallet) on Linux — so tokens are protected by the user's OS login
//! rather than written to disk in plaintext. Every keyring call goes
//! through [`Keyring`]: on its own thread, with a time limit, never
//! opening an unlock prompt.
//!
//! When the keyring can't take a secret (no keychain on the machine, or
//! a keyring that is locked, gone or not answering right now), the slot
//! writes its fallback file instead, logged at WARN. The write is
//! **atomic** (tmp-file + rename) and the file inherits restrictive
//! permissions — `0600` on Unix; on Windows the tmp file is opened with
//! `share_mode(0)` so concurrent opens are blocked for the duration of
//! the write.
//!
//! ## Invariants
//!
//! - **The file, when there is one, is the newest copy.** Every keyring
//!   save deletes it, so reads look at it first: a secret saved to the
//!   file while the keyring was locked is never shadowed by the older
//!   keyring entry once it unlocks (a rotated refresh token is kept).
//! - **Unknown is not absent.** A keyring that did not answer reads as
//!   [`Read::Unanswered`], never as [`Read::Absent`].
//!
//! ## Security notes
//!
//! - **Atomicity.** A crash mid-write cannot leave a truncated JSON
//!   that looks like a corrupted secret: the final file is either the
//!   previous version or the new one. See [`atomic_write_private`].
//! - **At rest.** A vault slot's fallback file is sealed
//!   ([`super::sealed`]); a plain one from before is migrated on its
//!   first read. A [`crate::KeychainSecret`]'s fallback (the local
//!   store's own key) stays plain: sealing a key with another key in a
//!   file beside it would add nothing.
//! - **Windows ACL.** `share_mode(0)` blocks concurrent opens while
//!   the tmp file is live but does not tighten the DACL — the file
//!   still inherits the parent directory's ACL.

mod file;

use super::os_keyring::{Keyring, KeyringError, KEYRING_SERVICE};
use super::sealed::{staged_path, FileSeal, Opened};
use crate::error::AuthError;
use file::{atomic_write_private, tmp_path_for};
pub(crate) use file::{load_from_path, save_to_path};
use std::io;
use std::path::PathBuf;
use tracing::{debug, warn};

#[cfg(all(test, unix))]
use file::open_private_for_write;
#[cfg(test)]
use std::path::Path;

/// What reading a [`SecretSlot`] found.
#[derive(Debug, PartialEq, Eq)]
pub(crate) enum Read {
    Found(String),
    /// Neither the keyring nor the file holds it
    Absent,
    /// Whether the secret is stored is unknown, and why
    Unanswered(String),
}

/// A named secret: keyring entry `aura/<user>` plus a fallback file.
#[derive(Debug, Clone)]
pub(crate) struct SecretSlot {
    /// The keyring and the entry's user; `None` keeps only the file
    keyring: Option<(Keyring, String)>,
    path: PathBuf,
    /// Seals the fallback file; `None` keeps it plain
    seal: Option<FileSeal>,
}

impl SecretSlot {
    /// Keyring-first slot: entry `aura/<user>` in `keyring`.
    pub(crate) fn keyring(keyring: Keyring, user: impl Into<String>, path: PathBuf) -> Self {
        Self {
            keyring: Some((keyring, user.into())),
            path,
            seal: None,
        }
    }

    /// File-only slot (tests and keyring-less vaults).
    pub(crate) fn file(path: PathBuf) -> Self {
        Self {
            keyring: None,
            path,
            seal: None,
        }
    }

    /// This slot with its fallback file sealed by `seal`.
    pub(crate) fn sealed(mut self, seal: FileSeal) -> Self {
        self.seal = Some(seal);
        self
    }

    /// Write `secret` to the fallback file: sealed when the slot seals.
    fn write_file(&self, secret: &str) -> Result<(), AuthError> {
        let Some(seal) = &self.seal else {
            return save_to_path(&self.path, secret);
        };
        let sealed = seal.seal(secret)?;
        if let Some(parent) = self.path.parent() {
            std::fs::create_dir_all(parent).map_err(|e| AuthError::CredentialIo {
                path: parent.to_path_buf(),
                source: e,
            })?;
        }
        atomic_write_private(&self.path, &sealed).map_err(|e| AuthError::CredentialIo {
            path: self.path.clone(),
            source: e,
        })
    }

    /// The fallback file's secret. A sealed file that can't be opened is
    /// an error; a plain one from before is returned and sealed in place
    /// ([`FileSeal::migrate`]), or left as it is when that fails.
    fn read_file(&self) -> Result<Option<String>, AuthError> {
        let Some(seal) = &self.seal else {
            return Ok(load_from_path(&self.path));
        };
        let bytes = match std::fs::read(&self.path) {
            Ok(bytes) => bytes,
            Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok(None),
            Err(e) => {
                return Err(AuthError::CredentialIo {
                    path: self.path.clone(),
                    source: e,
                })
            }
        };
        match seal.open(&self.path, &bytes)? {
            Opened::Sealed(secret) => Ok(Some(secret)),
            Opened::Plain(plain) => {
                match seal.migrate(&self.path, &plain, atomic_write_private) {
                    Ok(()) => debug!(path = %self.path.display(), "Credentials file sealed"),
                    Err(_) => warn!(
                        "Could not seal the plain credentials file; it is kept, and sealing is tried again next time"
                    ),
                }
                Ok(Some(plain.to_string()))
            }
        }
    }

    /// `aura/<user>`, for messages.
    fn entry_name(user: &str) -> String {
        format!("{KEYRING_SERVICE}/{user}")
    }

    /// Store `secret`. When the keyring can't take it for now, or the
    /// machine has none, the fallback file gets it instead.
    pub(crate) fn save(&self, secret: &str) -> Result<(), AuthError> {
        let Some((keyring, user)) = &self.keyring else {
            return self.write_file(secret);
        };
        match keyring.save(user, secret) {
            Ok(()) => {
                debug!(slot = %user, "Secret saved to OS keyring");
                // The file would shadow the entry: reads look at it first.
                self.remove_file_copy();
                Ok(())
            }
            Err(e) if e.is_unavailable() => {
                warn!(
                    "OS keyring unavailable; saving to the on-disk credentials file. \
                     This is a DEGRADED MODE — the secret is sealed with a key file beside it."
                );
                self.write_file(secret)
            }
            Err(e) => Err(AuthError::CredentialKeyring(format!(
                "saving {}: {e}",
                Self::entry_name(user)
            ))),
        }
    }

    fn remove_file_copy(&self) {
        match std::fs::remove_file(&self.path) {
            Ok(()) => debug!(path = %self.path.display(), "Fallback credentials file removed"),
            Err(e) if e.kind() == io::ErrorKind::NotFound => {}
            Err(_) => warn!(
                "Could not remove the fallback credentials file; it shadows the keyring entry"
            ),
        }
    }

    /// Read the secret: the fallback file when there is one, else the
    /// keyring.
    pub(crate) fn read(&self) -> Read {
        let file = self.read_file();
        let file_error = match file {
            Ok(Some(secret)) => return Read::Found(secret),
            Ok(None) => None,
            Err(e) => {
                debug!("Could not read the credentials file");
                Some(e.to_string())
            }
        };
        let Some((keyring, user)) = &self.keyring else {
            return file_error.map_or(Read::Absent, Read::Unanswered);
        };
        match keyring.read(user) {
            Ok(Some(secret)) => Read::Found(secret),
            Ok(None) => file_error.map_or(Read::Absent, Read::Unanswered),
            Err(e) => {
                debug!("Could not read the OS keyring");
                Read::Unanswered(format!("reading {}: {e}", Self::entry_name(user)))
            }
        }
    }

    /// Like [`Self::read`], as a `Result`, and a machine without a
    /// keyring backend counts as an answer: the fallback file is then the
    /// only place the secret can be, so no file means no secret. A
    /// keyring that is locked, gone or slow is an error, never `None`.
    pub(crate) fn read_answered(&self) -> Result<Option<String>, AuthError> {
        let Some((keyring, user)) = &self.keyring else {
            return self.read_file();
        };
        let file_error = match self.read_file() {
            Ok(Some(secret)) => return Ok(Some(secret)),
            Ok(None) => None,
            Err(e) => Some(e),
        };
        let read = keyring.read(user);
        match (read, file_error) {
            (Ok(Some(secret)), _) => Ok(Some(secret)),
            (Ok(None) | Err(KeyringError::NoStorage(_)), None) => Ok(None),
            (_, Some(file_error)) => Err(file_error),
            (Err(e @ KeyringError::Locked), None) => Err(AuthError::KeyringLocked(format!(
                "reading {}: {e}",
                Self::entry_name(user)
            ))),
            (Err(e), None) => Err(AuthError::CredentialKeyring(format!(
                "reading {}: {e}",
                Self::entry_name(user)
            ))),
        }
    }

    /// Unlock the keyring this slot's entry is in, showing the OS unlock
    /// prompt ([`Keyring::unlock`]). A file-only slot has nothing to
    /// unlock.
    pub(crate) fn unlock_keyring(&self) -> Result<(), AuthError> {
        match &self.keyring {
            Some((keyring, _)) => unlock(keyring),
            None => Ok(()),
        }
    }

    /// Unlink must keep the account available for retry if any copy remains.
    /// An unavailable keyring may still contain a previous access token.
    pub(crate) fn clear_plan(&self) -> Result<(), AuthError> {
        let keyring_result = match &self.keyring {
            Some((keyring, user)) => keyring.delete(user).map_err(|error| {
                let message = format!("removing {}: {error}", Self::entry_name(user));
                match error {
                    KeyringError::Locked => AuthError::KeyringLocked(message),
                    _ => AuthError::CredentialKeyring(message),
                }
            }),
            None => Ok(()),
        };
        // Attempt file cleanup even when the OS store is locked.
        keyring_result.and(self.clear_files())
    }

    /// Preserve the best-effort keyring behavior of identity sign-out.
    pub(crate) fn clear(&self) -> Result<(), AuthError> {
        if let Some((keyring, user)) = &self.keyring {
            match keyring.delete(user) {
                Ok(()) => debug!(slot = %user, "Secret cleared from OS keyring"),
                Err(e @ KeyringError::NoStorage(_)) => {
                    debug!(error = %e, "Keyring clear: no keyring");
                }
                Err(_) => warn!("Keyring clear failed; clearing the file fallback anyway"),
            }
        }
        self.clear_files()
    }

    fn clear_files(&self) -> Result<(), AuthError> {
        // Both the primary file and a staged migration can leave an atomic
        // write's temporary file behind after an interrupted save.
        let staged = staged_path(&self.path);
        let mut result = Ok(());
        for path in [
            self.path.clone(),
            tmp_path_for(&self.path),
            tmp_path_for(&staged),
            staged,
        ] {
            if let Err(source) = std::fs::remove_file(&path) {
                if source.kind() != io::ErrorKind::NotFound && result.is_ok() {
                    result = Err(AuthError::CredentialIo { path, source });
                }
            }
        }
        result
    }
}

/// Unlock `keyring` with its prompt. A machine without a keyring has
/// nothing to unlock; a dismissed or unanswered prompt leaves it locked.
pub(crate) fn unlock(keyring: &Keyring) -> Result<(), AuthError> {
    match keyring.unlock() {
        Ok(()) | Err(KeyringError::NoStorage(_)) => Ok(()),
        Err(KeyringError::Locked) => Err(AuthError::KeyringLocked(
            "the OS keyring is still locked: its unlock prompt was dismissed or not answered"
                .to_owned(),
        )),
        Err(e) => Err(AuthError::CredentialKeyring(format!(
            "unlocking the OS keyring: {e}"
        ))),
    }
}

#[cfg(test)]
mod tests;
