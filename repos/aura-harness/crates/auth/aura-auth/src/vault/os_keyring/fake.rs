//! A keyring for tests: entries in memory, calls that can be held until
//! the test releases them, a lock, and a log of what was asked.

use super::{lock, Backend, Keyring, KeyringError};
use std::collections::HashMap;
use std::sync::{Arc, Condvar, Mutex};
use std::time::Duration;

/// What a fake keyring holds and how it behaves; shared with the test.
#[derive(Default)]
pub(crate) struct FakeKeyring {
    entries: Mutex<HashMap<String, String>>,
    /// Calls for entries starting with this wait until [`Self::release`]
    hold: Mutex<Option<String>>,
    released: Condvar,
    locked: Mutex<bool>,
    calls: Mutex<Vec<String>>,
}

impl FakeKeyring {
    /// A keyring thread over a new fake, whose callers wait at most `limit`.
    pub(crate) fn spawn(limit: Duration) -> (Keyring, Arc<Self>) {
        let fake = Arc::new(Self::default());
        let backend = Arc::clone(&fake);
        let keyring = Keyring::spawn(move || Box::new(FakeBackend(backend)), limit);
        (keyring, fake)
    }

    /// Hold calls for entries starting with `prefix` (`""` holds all).
    pub(crate) fn hold(&self, prefix: &str) {
        *lock(&self.hold) = Some(prefix.to_owned());
    }

    /// Let held calls, and later ones, through.
    pub(crate) fn release(&self) {
        *lock(&self.hold) = None;
        self.released.notify_all();
    }

    /// Answer every call as a locked keyring does.
    pub(crate) fn lock_keyring(&self) {
        *lock(&self.locked) = true;
    }

    /// Store `secret` under `user`, as another process might have.
    pub(crate) fn put(&self, user: &str, secret: &str) {
        lock(&self.entries).insert(user.to_owned(), secret.to_owned());
    }

    /// What is stored under `user`.
    pub(crate) fn entry(&self, user: &str) -> Option<String> {
        lock(&self.entries).get(user).cloned()
    }

    /// Calls made so far, as `read <user>`, `save <user>`, `delete <user>`.
    pub(crate) fn calls(&self) -> Vec<String> {
        lock(&self.calls).clone()
    }

    fn call(&self, what: &str, user: &str) -> Result<(), KeyringError> {
        lock(&self.calls).push(format!("{what} {user}"));
        let mut hold = lock(&self.hold);
        while hold
            .as_deref()
            .is_some_and(|prefix| user.starts_with(prefix))
        {
            hold = self
                .released
                .wait(hold)
                .unwrap_or_else(std::sync::PoisonError::into_inner);
        }
        drop(hold);
        if *lock(&self.locked) {
            return Err(KeyringError::Locked);
        }
        Ok(())
    }
}

struct FakeBackend(Arc<FakeKeyring>);

impl Backend for FakeBackend {
    fn read(&mut self, user: &str) -> Result<Option<String>, KeyringError> {
        self.0.call("read", user)?;
        Ok(self.0.entry(user))
    }

    fn save(&mut self, user: &str, secret: &str) -> Result<(), KeyringError> {
        self.0.call("save", user)?;
        self.0.put(user, secret);
        Ok(())
    }

    fn delete(&mut self, user: &str) -> Result<(), KeyringError> {
        self.0.call("delete", user)?;
        lock(&self.0.entries).remove(user);
        Ok(())
    }
}
