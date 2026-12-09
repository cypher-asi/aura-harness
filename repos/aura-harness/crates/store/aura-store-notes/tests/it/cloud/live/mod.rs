//! Sync against textcat's live cloud, in a library made for the run and
//! deleted after it. Never run in CI: every test is ignored, and passes
//! at once when `AURA_NOTES_LIVE_TOKEN` (a zOS access token) is unset.
//!
//! ```text
//! AURA_NOTES_LIVE_TOKEN=... cargo test -p aura-store-notes --test it \
//!     cloud::live:: -- --ignored --nocapture --test-threads=1
//! ```
//!
//! `TEXTCAT_CLOUD_API_URL` points it at another deployment. The tests
//! touch only the library they made (`aura-sync-test-<16 hex>`) and
//! folders in `tempfile` directories; the token is never printed.

mod scenarios;

use super::Device;
use aura_store_notes::sync::http::{base_url_from, HttpCloud, HttpConfig};
use aura_store_notes::sync::wire::FileEntry;
use aura_store_notes::sync::SyncCloud;
use std::collections::BTreeMap;
use std::hash::{BuildHasher, Hasher};
use std::time::{SystemTime, UNIX_EPOCH};

/// The variable holding the zOS token the live tests sign in with.
pub(super) const TOKEN_VAR: &str = "AURA_NOTES_LIVE_TOKEN";

/// The token, or `None` (the test is skipped) when unset.
pub(super) fn live_token() -> Option<String> {
    let token = std::env::var(TOKEN_VAR).ok()?.trim().to_owned();
    if token.is_empty() {
        eprintln!("{TOKEN_VAR} is unset: the live test is skipped");
        return None;
    }
    Some(token)
}

/// 16 random hex characters, from the standard library's hasher seed.
fn random_hex(bytes: usize) -> String {
    let mut out = String::new();
    while out.len() < bytes {
        let mut hasher = std::collections::hash_map::RandomState::new().build_hasher();
        hasher.write_u128(now_ms().into());
        out.push_str(&format!("{:016x}", hasher.finish()));
    }
    out.truncate(bytes);
    out
}

pub(super) fn now_ms() -> u64 {
    let since = SystemTime::now().duration_since(UNIX_EPOCH).unwrap();
    u64::try_from(since.as_millis()).unwrap()
}

/// A client of the live cloud, as a device with a fresh id.
pub(super) fn live_cloud(token: &str) -> HttpCloud {
    HttpCloud::new(HttpConfig {
        base_url: base_url_from(|name| std::env::var(name).ok()),
        token: token.to_owned(),
        device_id: random_hex(24),
    })
    .unwrap()
}

/// The library made for one run; deleted when dropped.
pub(super) struct LiveLibrary {
    pub cloud: HttpCloud,
    pub id: String,
    pub name: String,
}

impl LiveLibrary {
    /// Make a library no one has: refuses to go on if the name is taken.
    pub fn create(token: &str) -> Self {
        let cloud = live_cloud(token);
        let name = format!("aura-sync-test-{}", random_hex(16));
        let before = cloud.libraries().unwrap();
        assert!(before.iter().all(|l| l.name != name), "{name} is taken");
        let library = cloud.create_library(&name).unwrap();
        assert_eq!(library.name, name, "the cloud renamed the test library");
        eprintln!("made the test library {name} ({})", library.id);
        Self {
            cloud,
            id: library.id,
            name,
        }
    }

    /// A device synced to this library.
    pub fn device(&self, token: &str, name: &'static str) -> Device {
        let mut device = Device::with_cloud(live_cloud(token), &self.id, name);
        device.now_ms = now_ms();
        device
    }

    /// Every path's newest row, read from 0.
    pub fn rows(&self) -> BTreeMap<String, FileEntry> {
        rows_of(&self.cloud, &self.id)
    }

    /// Delete the library, and check the cloud no longer lists it.
    pub fn delete(&self) {
        self.cloud.delete_library(&self.id).unwrap();
        let after = self.cloud.libraries().unwrap();
        assert!(after.iter().all(|l| l.id != self.id), "still listed");
        eprintln!("deleted the test library {}", self.name);
    }
}

impl Drop for LiveLibrary {
    fn drop(&mut self) {
        // Deleting twice answers 404, which is fine: it is gone.
        if let Err(error) = self.cloud.delete_library(&self.id) {
            eprintln!("deleting {} on drop: {error}", self.name);
        }
    }
}

/// Every path's newest row in `library`, read from 0.
pub(super) fn rows_of(cloud: &dyn SyncCloud, library: &str) -> BTreeMap<String, FileEntry> {
    let mut rows: BTreeMap<String, FileEntry> = BTreeMap::new();
    let mut since = 0;
    loop {
        let page = cloud.changes(library, since).unwrap();
        for entry in page.entries {
            let newer = rows
                .get(&entry.path)
                .is_none_or(|kept| kept.seq < entry.seq);
            if newer {
                rows.insert(entry.path.clone(), entry);
            }
        }
        if !page.more || page.cursor <= since {
            return rows;
        }
        since = page.cursor;
    }
}

/// `len` bytes that don't compress, the same every run.
pub(super) fn noise(len: usize) -> Vec<u8> {
    let mut state: u64 = 0x9e37_79b9_7f4a_7c15;
    (0..len)
        .map(|_| {
            state ^= state << 13;
            state ^= state >> 7;
            state ^= state << 17;
            state.to_le_bytes()[0]
        })
        .collect()
}
