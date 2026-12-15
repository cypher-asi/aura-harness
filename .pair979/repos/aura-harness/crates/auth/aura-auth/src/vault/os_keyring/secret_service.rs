//! The Secret Service backend (gnome-keyring, KWallet) over D-Bus.
//!
//! Unlike the `keyring` crate this backend replaces, it keeps one
//! connection and one DH-encrypted session for the life of the process
//! (reconnecting once when the daemon has restarted under it), and it
//! never unlocks anything on its own: the session's prompt limit is 0,
//! and an entry found only among the locked ones is
//! [`KeyringError::Locked`]. Only [`Backend::unlock`], for a person's
//! explicit unlock action, opens a connection that may prompt.
//!
//! Entries keep the attributes `keyring` 3 gave them (`service`,
//! `username`, `target=default`), so entries saved before are found.

use super::{Backend, KeyringError, KEYRING_SERVICE};
use dbus_secret_service::{EncryptionType, Error, SearchItemsResult, SecretService};
use std::collections::HashMap;
use std::time::Duration;
use tracing::debug;

/// The collection `keyring` 3 saved aura's entries to.
const TARGET: &str = "default";

/// The D-Bus error the Secret Service answers for a locked object.
const IS_LOCKED: &str = "org.freedesktop.Secret.Error.IsLocked";

pub(super) fn backend() -> Box<dyn Backend> {
    Box::new(SecretServiceBackend::default())
}

/// The Secret Service, connected on first use.
#[derive(Default)]
pub(super) struct SecretServiceBackend {
    service: Option<SecretService>,
}

impl SecretServiceBackend {
    /// Run `op` on the kept session. A D-Bus failure on a session kept
    /// from before (the daemon restarted) reconnects and runs it once more.
    fn with_service<T>(
        &mut self,
        op: impl Fn(&SecretService) -> Result<T, Error>,
    ) -> Result<T, KeyringError> {
        let reused = self.service.is_some();
        match op(self.service()?) {
            Err(Error::Dbus(e)) if reused => {
                debug!(error = %e, "Secret Service session failed; connecting again");
                self.service = None;
                let again = op(self.service()?);
                again.map_err(|e| self.failed(e))
            }
            answer => answer.map_err(|e| self.failed(e)),
        }
    }

    fn service(&mut self) -> Result<&SecretService, KeyringError> {
        if self.service.is_none() {
            // A prompt limit of 0 fails anything that would prompt at once,
            // before a prompt is shown.
            let service = SecretService::connect_with_max_prompt_timeout(EncryptionType::Dh, 0)
                .map_err(classify)?;
            self.service = Some(service);
        }
        self.service
            .as_ref()
            .ok_or_else(|| KeyringError::Failed("no Secret Service session".into()))
    }

    /// `e` as a [`KeyringError`], dropping a session D-Bus failed on.
    fn failed(&mut self, e: Error) -> KeyringError {
        if matches!(e, Error::Dbus(_)) {
            self.service = None;
        }
        classify(e)
    }
}

impl Backend for SecretServiceBackend {
    fn read(&mut self, user: &str) -> Result<Option<String>, KeyringError> {
        let secret = self.with_service(|ss| {
            let found = search(ss, user)?;
            match (found.unlocked.first(), found.locked.is_empty()) {
                (Some(item), _) => item.get_secret().map(Some),
                (None, true) => Ok(None),
                (None, false) => Err(Error::Locked),
            }
        })?;
        secret
            .map(|bytes| {
                String::from_utf8(bytes).map_err(|_| {
                    KeyringError::Failed(format!("entry {KEYRING_SERVICE}/{user} is not text"))
                })
            })
            .transpose()
    }

    fn save(&mut self, user: &str, secret: &str) -> Result<(), KeyringError> {
        self.with_service(|ss| {
            let found = search(ss, user)?;
            if let Some(item) = found.unlocked.first() {
                return item.set_secret(secret.as_bytes(), "text/plain");
            }
            if !found.locked.is_empty() {
                return Err(Error::Locked);
            }
            let collection = ss.get_default_collection()?;
            if collection.is_locked()? {
                return Err(Error::Locked);
            }
            let label = format!("{user}@{KEYRING_SERVICE}:{TARGET} (aura)");
            let mut attributes = attributes(user);
            attributes.insert("application", "rust-keyring");
            collection.create_item(&label, attributes, secret.as_bytes(), true, "text/plain")?;
            Ok(())
        })
    }

    fn delete(&mut self, user: &str) -> Result<(), KeyringError> {
        self.with_service(|ss| {
            let found = search(ss, user)?;
            for item in &found.unlocked {
                item.delete()?;
            }
            if found.locked.is_empty() {
                Ok(())
            } else {
                Err(Error::Locked)
            }
        })
    }

    /// Over a connection of its own, made for this unlock and dropped
    /// after it, whose prompt limit is `limit`: the kept session keeps
    /// its limit of 0, so nothing else ever prompts.
    fn unlock(&mut self, limit: Duration) -> Result<(), KeyringError> {
        let seconds = limit.as_secs().max(1);
        let ss = SecretService::connect_with_max_prompt_timeout(EncryptionType::Dh, seconds)
            .map_err(classify)?;
        unlock_aura(&ss).map_err(classify)
    }
}

/// Unlock the default collection when it is locked, then any of aura's
/// entries still locked (they may be in another collection).
fn unlock_aura(ss: &SecretService) -> Result<(), Error> {
    let collection = ss.get_default_collection()?;
    if collection.is_locked()? {
        collection.unlock()?;
    }
    let found = ss.search_items(HashMap::from([("service", KEYRING_SERVICE)]))?;
    if found.locked.is_empty() {
        return Ok(());
    }
    let locked: Vec<_> = found.locked.iter().collect();
    ss.unlock_all(&locked)
}

fn attributes(user: &str) -> HashMap<&str, &str> {
    HashMap::from([
        ("service", KEYRING_SERVICE),
        ("username", user),
        ("target", TARGET),
    ])
}

/// Entries for `user`; failing that, the ones older `keyring` versions
/// saved without a target.
fn search<'a>(
    ss: &'a SecretService,
    user: &str,
) -> Result<SearchItemsResult<dbus_secret_service::Item<'a>>, Error> {
    let found = ss.search_items(attributes(user))?;
    if !found.unlocked.is_empty() || !found.locked.is_empty() {
        return Ok(found);
    }
    ss.search_items(HashMap::from([
        ("service", KEYRING_SERVICE),
        ("username", user),
    ]))
}

fn classify(e: Error) -> KeyringError {
    match e {
        Error::Locked | Error::Prompt => KeyringError::Locked,
        Error::Dbus(e) if e.name() == Some(IS_LOCKED) => KeyringError::Locked,
        Error::Dbus(e) => KeyringError::Unavailable(e.to_string()),
        Error::Unavailable | Error::NoResult => KeyringError::Unavailable(e.to_string()),
        other => KeyringError::Failed(other.to_string()),
    }
}
