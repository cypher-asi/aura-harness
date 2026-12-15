//! Test helpers for other crates: a fake OS keychain. Compiled in and
//! hidden from the docs, not behind a feature.

use crate::keychain::KeychainSecret;
use crate::vault::os_keyring::fake::FakeKeyring;
use crate::vault::os_keyring::KEYRING_TIMEOUT;
use crate::vault::Keyring;
use std::fmt;
use std::path::PathBuf;
use std::sync::Arc;
use std::time::Duration;

/// A keyring thread over an in-memory keychain that a test can lock,
/// hold, refuse to unlock and look into.
#[derive(Clone)]
pub struct FakeKeychain {
    keyring: Keyring,
    fake: Arc<FakeKeyring>,
}

impl fmt::Debug for FakeKeychain {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("FakeKeychain").finish_non_exhaustive()
    }
}

impl Default for FakeKeychain {
    fn default() -> Self {
        Self::new()
    }
}

impl FakeKeychain {
    /// An unlocked, empty keychain whose callers wait the real limit.
    #[must_use]
    pub fn new() -> Self {
        Self::with_limit(KEYRING_TIMEOUT)
    }

    /// [`Self::new`] whose callers wait at most `limit`.
    #[must_use]
    pub fn with_limit(limit: Duration) -> Self {
        let (keyring, fake) = FakeKeyring::spawn(limit);
        Self { keyring, fake }
    }

    /// The secret `aura/<user>` in this keychain, falling back to
    /// `fallback_file`.
    #[must_use]
    pub fn secret(&self, user: impl Into<String>, fallback_file: PathBuf) -> KeychainSecret {
        KeychainSecret::in_keyring(self.keyring.clone(), user, fallback_file)
    }

    /// Answer every call as a locked keychain does, until an unlock.
    pub fn lock(&self) {
        self.fake.lock_keyring();
    }

    /// Make unlocks fail, as a dismissed prompt does.
    pub fn refuse_unlock(&self) {
        self.fake.refuse_unlock();
    }

    /// Hold calls for entries starting with `prefix` until
    /// [`Self::release`]; `""` holds every call, unlocks too.
    pub fn hold(&self, prefix: &str) {
        self.fake.hold(prefix);
    }

    /// Let held calls, and later ones, through.
    pub fn release(&self) {
        self.fake.release();
    }

    /// Store `secret` under `user`, as another process might have.
    pub fn put(&self, user: &str, secret: &str) {
        self.fake.put(user, secret);
    }

    /// What is stored under `user`.
    #[must_use]
    pub fn entry(&self, user: &str) -> Option<String> {
        self.fake.entry(user)
    }

    /// Calls made so far, as `read <user>`, `save <user>`,
    /// `delete <user>` and `unlock`.
    #[must_use]
    pub fn calls(&self) -> Vec<String> {
        self.fake.calls()
    }
}
