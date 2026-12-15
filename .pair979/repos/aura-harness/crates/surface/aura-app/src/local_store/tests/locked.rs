//! A sealed store whose key is in a locked OS keyring: it waits for an
//! unlock, makes no new key, and opens once unlocked.

use super::support::{assert_readable, fill, Written};
use crate::local_store::{try_open, KeySource, LockedStore, StoreOpening};
use aura_auth::testing::FakeKeychain;
use aura_store_db::RocksStore;
use std::path::PathBuf;
use std::sync::Arc;
use tempfile::TempDir;

/// The keychain entry's user.
const ENTRY: &str = "store-key:test";

/// A data directory whose store key is in a fake OS keychain.
struct Keychained {
    dir: TempDir,
    keychain: FakeKeychain,
}

impl Keychained {
    fn new() -> Self {
        Self {
            dir: TempDir::new().unwrap(),
            keychain: FakeKeychain::new(),
        }
    }

    fn data(&self) -> PathBuf {
        self.dir.path().to_path_buf()
    }

    fn db(&self) -> PathBuf {
        self.data().join("db")
    }

    fn fallback_key(&self) -> PathBuf {
        self.data().join(".aura-store-key")
    }

    fn keys(&self) -> KeySource {
        KeySource::Keychain {
            secret: self.keychain.secret(ENTRY, self.fallback_key()),
            label: "the fake keychain".to_string(),
        }
    }

    fn try_open(&self) -> StoreOpening {
        try_open(&self.data(), &self.db(), self.keys()).unwrap()
    }

    /// A sealed store holding [`fill`]'s data, closed, its key in the
    /// keychain, which is then locked.
    fn sealed_then_locked(&self) -> Written {
        let StoreOpening::Open(store) = self.try_open() else {
            panic!("an unlocked keychain opens");
        };
        assert!(store.cipher().is_some());
        let written = fill(&store);
        drop(store);
        self.keychain.lock();
        written
    }
}

fn locked(opening: StoreOpening) -> LockedStore {
    match opening {
        StoreOpening::Locked(locked) => locked,
        StoreOpening::Open(_) => panic!("expected a locked keyring"),
    }
}

fn open(opening: StoreOpening) -> Arc<RocksStore> {
    match opening {
        StoreOpening::Open(store) => store,
        StoreOpening::Locked(locked) => panic!("still locked: {}", locked.reason()),
    }
}

#[test]
fn a_locked_keyring_waits_for_an_unlock_and_makes_no_key() {
    let f = Keychained::new();
    let written = f.sealed_then_locked();
    let key = f.keychain.entry(ENTRY).expect("the key is in the keychain");
    let calls_before = f.keychain.calls().len();

    let waiting = locked(f.try_open());
    assert!(waiting.reason().contains("locked"), "{}", waiting.reason());
    assert!(
        waiting.reason().contains("/unlock-keyring"),
        "names the action: {}",
        waiting.reason()
    );
    let since_lock = f.keychain.calls()[calls_before..].to_vec();
    assert!(
        since_lock.iter().all(|call| call.starts_with("read ")),
        "only reads while locked, no save and no unlock: {since_lock:?}"
    );
    assert!(!f.fallback_key().exists(), "no key file was made");
    assert_eq!(f.keychain.entry(ENTRY), Some(key.clone()), "key unchanged");

    let store = waiting.unlock_and_open_blocking().unwrap();
    assert!(store.cipher().is_some());
    assert_readable(&store, &written);
    let after_lock = f.keychain.calls()[calls_before..].to_vec();
    let unlocks = after_lock.iter().filter(|c| *c == "unlock").count();
    assert_eq!(unlocks, 1, "{after_lock:?}");
    assert!(
        !after_lock.iter().any(|c| c.starts_with("save ")),
        "{after_lock:?}"
    );
    assert_eq!(f.keychain.entry(ENTRY), Some(key));
}

#[test]
fn a_refused_unlock_stays_locked() {
    let f = Keychained::new();
    f.sealed_then_locked();
    f.keychain.refuse_unlock();
    let waiting = locked(f.try_open());
    let err = waiting
        .unlock_and_open_blocking()
        .err()
        .expect("a refused unlock fails");
    assert!(err.is_keyring_locked(), "{err}");
    assert!(!err.is_fatal());
    assert!(!f.fallback_key().exists());
    // Still waiting: the next attempt can unlock it.
    assert!(matches!(f.try_open(), StoreOpening::Locked(_)));
}

#[test]
fn an_unencrypted_store_with_a_locked_keyring_opens_as_it_is() {
    let f = Keychained::new();
    let written = fill(&RocksStore::open(f.db(), false).unwrap());
    f.keychain.lock();

    let store = open(f.try_open());
    assert!(store.cipher().is_none(), "encrypted on a later start");
    assert_readable(&store, &written);
    assert_eq!(f.keychain.entry(ENTRY), None, "no key was made");
    assert!(!f.fallback_key().exists());
    assert!(!f.keychain.calls().iter().any(|c| c.starts_with("save ")));
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn the_async_unlock_opens_off_the_runtime() {
    let f = Keychained::new();
    let written = f.sealed_then_locked();
    let waiting = locked(f.try_open());
    let store = waiting.unlock_and_open().await.unwrap();
    assert_readable(&store, &written);
}
