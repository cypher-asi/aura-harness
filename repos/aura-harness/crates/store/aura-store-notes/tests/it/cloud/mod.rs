//! Sync against the stub of textcat's cloud: the HTTP client route by
//! route, and whole passes between two devices.

mod client;
mod conflicts;
mod live;
mod pass;
mod skipped;

use aura_core_notes::RootId;
use aura_store_notes::sync::http::{HttpCloud, HttpConfig};
use aura_store_notes::sync::stub::StubCloud;
use aura_store_notes::sync::{sync_root, CloudError, Pass, PassReport, SyncCloud, SyncState};
use aura_store_notes::trash::Trash;
use aura_store_notes::{Root, Roots};

pub(super) const TOKEN: &str = "zos-token";
/// 2026-10-11 18:42 UTC
pub(super) const NOW_MS: u64 = 1_791_744_120_000;

pub(super) fn client_with(stub: &StubCloud, token: &str) -> HttpCloud {
    HttpCloud::new(HttpConfig {
        base_url: format!("{}/", stub.url()),
        token: token.into(),
        device_id: "a1b2c3d4e5f6a1b2c3d4e5f6".into(),
    })
    .unwrap()
}

pub(super) fn client(stub: &StubCloud) -> HttpCloud {
    client_with(stub, TOKEN)
}

/// A library made in `stub` for the tests.
pub(super) fn library(stub: &StubCloud) -> String {
    client(stub).create_library("Notes").unwrap().id
}

/// One device: a root folder, its trash and its sync state.
pub(super) struct Device {
    pub dir: tempfile::TempDir,
    pub roots: Roots,
    pub trash: Trash,
    pub state: SyncState,
    pub cloud: HttpCloud,
    pub name: &'static str,
    pub now_ms: u64,
}

impl Device {
    pub fn new(stub: &StubCloud, library: &str, name: &'static str) -> Self {
        Self::with_cloud(client(stub), library, name)
    }

    pub fn with_cloud(cloud: HttpCloud, library: &str, name: &'static str) -> Self {
        let dir = tempfile::tempdir().unwrap();
        std::fs::create_dir(dir.path().join("notes")).unwrap();
        let root = Root::new(RootId::new("home").unwrap(), dir.path().join("notes"));
        let trash = Trash::open(dir.path().join("trash")).unwrap();
        Self {
            roots: Roots::new(vec![root]),
            trash,
            state: SyncState::linked(library),
            cloud,
            name,
            now_ms: NOW_MS,
            dir,
        }
    }

    pub fn try_sync(&mut self) -> Result<PassReport, CloudError> {
        let pass = Pass {
            root: &self.roots.all()[0],
            roots: &self.roots,
            cloud: &self.cloud,
            trash: &self.trash,
            device: self.name,
            now_ms: self.now_ms,
        };
        sync_root(&pass, &mut self.state)
    }

    pub fn sync(&mut self) -> PassReport {
        self.try_sync().unwrap()
    }

    /// Pass until nothing is left behind; the last report.
    pub fn settle(&mut self) -> PassReport {
        for _ in 0..5 {
            let report = self.sync();
            if !report.rerun {
                return report;
            }
        }
        panic!("sync didn't settle");
    }

    pub fn file(&self, path: &str) -> std::path::PathBuf {
        self.dir.path().join("notes").join(path)
    }

    pub fn write(&self, path: &str, text: &str) {
        let file = self.file(path);
        std::fs::create_dir_all(file.parent().unwrap()).unwrap();
        std::fs::write(file, text).unwrap();
    }

    pub fn read(&self, path: &str) -> Option<String> {
        std::fs::read_to_string(self.file(path)).ok()
    }
}

pub(super) fn text(stub: &StubCloud, library: &str, path: &str) -> Option<String> {
    stub.file(library, path)
        .map(|bytes| String::from_utf8(bytes).unwrap())
}
