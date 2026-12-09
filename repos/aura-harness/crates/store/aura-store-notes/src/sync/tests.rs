use super::*;
use crate::roots::{Root, Roots};
use crate::trash::Trash;
use aura_core_notes::RootId;
use std::collections::HashMap;
use std::sync::Mutex;

/// A cloud in memory: one library's files by path.
#[derive(Default)]
struct FakeCloud {
    files: Mutex<HashMap<NotePath, Vec<u8>>>,
    /// Makes the next put fail as if the file changed in the cloud
    refuse_next_put: Mutex<bool>,
}

fn hash(bytes: &[u8]) -> String {
    crate::files::digest(bytes)
}

impl SyncCloud for FakeCloud {
    fn list(&self, _library: &str) -> Result<Vec<RemoteFile>, CloudError> {
        Ok(self
            .files
            .lock()
            .unwrap()
            .iter()
            .map(|(path, bytes)| RemoteFile {
                path: path.clone(),
                hash: hash(bytes),
            })
            .collect())
    }

    fn get(&self, _library: &str, path: &NotePath) -> Result<Vec<u8>, CloudError> {
        self.files
            .lock()
            .unwrap()
            .get(path)
            .cloned()
            .ok_or_else(|| CloudError::Other("missing".into()))
    }

    fn put(
        &self,
        _library: &str,
        path: &NotePath,
        bytes: &[u8],
        expected: Option<&str>,
    ) -> Result<String, CloudError> {
        let mut files = self.files.lock().unwrap();
        let now = files.get(path).map(|b| hash(b));
        let refused = std::mem::take(&mut *self.refuse_next_put.lock().unwrap());
        if refused || now.as_deref() != expected {
            return Err(CloudError::Changed(path.clone()));
        }
        files.insert(path.clone(), bytes.to_vec());
        Ok(hash(bytes))
    }

    fn delete(&self, _library: &str, path: &NotePath, expected: &str) -> Result<(), CloudError> {
        let mut files = self.files.lock().unwrap();
        if files.get(path).map(|b| hash(b)).as_deref() != Some(expected) {
            return Err(CloudError::Changed(path.clone()));
        }
        files.remove(path);
        Ok(())
    }
}

struct Device {
    dir: tempfile::TempDir,
    roots: Roots,
    trash: Trash,
    state: SyncState,
}

impl Device {
    fn new() -> Self {
        let dir = tempfile::tempdir().unwrap();
        std::fs::create_dir(dir.path().join("notes")).unwrap();
        let root = Root::new(RootId::new("home").unwrap(), dir.path().join("notes"));
        let trash = Trash::open(dir.path().join("trash")).unwrap();
        Self {
            roots: Roots::new(vec![root]),
            trash,
            state: SyncState::linked("lib-1"),
            dir,
        }
    }

    fn sync(&mut self, cloud: &FakeCloud) -> PassReport {
        let pass = Pass {
            root: &self.roots.all()[0],
            roots: &self.roots,
            cloud,
            trash: &self.trash,
            device: "laptop",
            date: "2026-12-09",
            now_ms: 1,
        };
        sync_root(&pass, &mut self.state).unwrap()
    }

    fn file(&self, path: &str) -> std::path::PathBuf {
        self.dir.path().join("notes").join(path)
    }

    fn write(&self, path: &str, text: &str) {
        let file = self.file(path);
        std::fs::create_dir_all(file.parent().unwrap()).unwrap();
        std::fs::write(file, text).unwrap();
    }

    fn read(&self, path: &str) -> String {
        std::fs::read_to_string(self.file(path)).unwrap()
    }
}

fn path(p: &str) -> NotePath {
    NotePath::new(p).unwrap()
}

fn cloud_with(files: &[(&str, &str)]) -> FakeCloud {
    let cloud = FakeCloud::default();
    for (p, text) in files {
        cloud
            .files
            .lock()
            .unwrap()
            .insert(path(p), text.as_bytes().to_vec());
    }
    cloud
}

fn in_cloud(cloud: &FakeCloud, p: &str) -> Option<String> {
    cloud
        .files
        .lock()
        .unwrap()
        .get(&path(p))
        .map(|b| String::from_utf8(b.clone()).unwrap())
}

#[test]
fn a_first_pass_joins_both_sides_and_a_second_does_nothing() {
    let cloud = cloud_with(&[("w/remote.md", "from the cloud")]);
    let mut device = Device::new();
    device.write("local.md", "from here");
    let first = device.sync(&cloud);
    assert_eq!((first.uploaded, first.downloaded), (1, 1));
    assert_eq!(device.read("w/remote.md"), "from the cloud");
    assert_eq!(in_cloud(&cloud, "local.md").as_deref(), Some("from here"));
    assert_eq!(device.sync(&cloud), PassReport::default());
}

#[test]
fn a_change_on_one_side_reaches_the_other() {
    let cloud = cloud_with(&[("a.md", "v1")]);
    let mut device = Device::new();
    device.sync(&cloud);
    device.write("a.md", "v2 here");
    assert_eq!(device.sync(&cloud).uploaded, 1);
    assert_eq!(in_cloud(&cloud, "a.md").as_deref(), Some("v2 here"));
    cloud
        .files
        .lock()
        .unwrap()
        .insert(path("a.md"), b"v3 there".to_vec());
    assert_eq!(device.sync(&cloud).downloaded, 1);
    assert_eq!(device.read("a.md"), "v3 there");
}

#[test]
fn a_conflict_keeps_both_with_the_clouds_as_a_copy() {
    let cloud = cloud_with(&[("Plan.md", "v1")]);
    let mut device = Device::new();
    device.sync(&cloud);
    device.write("Plan.md", "mine");
    cloud
        .files
        .lock()
        .unwrap()
        .insert(path("Plan.md"), b"theirs".to_vec());
    let report = device.sync(&cloud);
    assert_eq!(
        report.conflicts,
        [path("Plan (conflict laptop 2026-12-09).md")]
    );
    assert_eq!(device.read("Plan.md"), "mine");
    assert_eq!(
        device.read("Plan (conflict laptop 2026-12-09).md"),
        "theirs"
    );
    assert_eq!(in_cloud(&cloud, "Plan.md").as_deref(), Some("mine"));
    device.sync(&cloud);
    assert_eq!(
        in_cloud(&cloud, "Plan (conflict laptop 2026-12-09).md").as_deref(),
        Some("theirs"),
        "the copy goes up next"
    );
}

#[test]
fn deletions_reach_the_other_side_and_the_clouds_go_to_the_trash() {
    let cloud = cloud_with(&[("a.md", "a"), ("b.md", "b")]);
    let mut device = Device::new();
    device.sync(&cloud);
    std::fs::remove_file(device.file("a.md")).unwrap();
    cloud.files.lock().unwrap().remove(&path("b.md"));
    let report = device.sync(&cloud);
    assert_eq!((report.deleted_remote, report.trashed), (1, 1));
    assert_eq!(in_cloud(&cloud, "a.md"), None);
    assert!(!device.file("b.md").exists());
    assert_eq!(device.trash.list().unwrap().len(), 1, "kept in the trash");
}

#[test]
fn a_deletion_loses_to_a_change_on_the_other_side() {
    let cloud = cloud_with(&[("a.md", "v1")]);
    let mut device = Device::new();
    device.sync(&cloud);
    std::fs::remove_file(device.file("a.md")).unwrap();
    cloud
        .files
        .lock()
        .unwrap()
        .insert(path("a.md"), b"edited there".to_vec());
    device.sync(&cloud);
    assert_eq!(device.read("a.md"), "edited there");
}

#[test]
fn a_failed_upload_is_tried_again_next_pass() {
    let cloud = FakeCloud::default();
    let mut device = Device::new();
    device.write("a.md", "x");
    *cloud.refuse_next_put.lock().unwrap() = true;
    let report = device.sync(&cloud);
    assert_eq!(report.failed.len(), 1);
    assert!(device.state.base.is_empty(), "nothing settled");
    assert_eq!(device.sync(&cloud).uploaded, 1);
}

#[test]
fn the_state_round_trips_and_names_and_polls_are_textcats() {
    let dir = tempfile::tempdir().unwrap();
    let mut state = SyncState::linked("lib");
    state.base.insert(path("a/b.md"), "h".into());
    let file = dir.path().join("sync").join("home.json");
    state.save(&file).unwrap();
    assert_eq!(SyncState::load(&file), Some(state));
    assert_eq!(
        conflict_name("notes", "my/pc", "d"),
        "notes (conflict my-pc d)"
    );
    assert_eq!(poll_interval(true).as_secs(), 5);
    assert_eq!(poll_interval(false).as_secs(), 60);
}
