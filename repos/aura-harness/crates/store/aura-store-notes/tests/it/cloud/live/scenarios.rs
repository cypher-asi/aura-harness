//! The live round trip: create, edit, rename, delete, a conflict and a
//! file at the cloud's size limit, between two devices; then a refused
//! token.

use super::{live_cloud, live_token, noise, LiveLibrary};
use crate::cloud::Device;
use aura_store_notes::sync::naming::{conflict_name, sha256_hex, utc_minute};
use aura_store_notes::sync::{CloudError, Failure, SyncCloud};
use std::collections::BTreeMap;
use std::path::Path;

const UNICODE: &str = "Café ünïcode 日本.md";

/// Every file under `dir`, by `/`-separated path, with its bytes.
fn files_under(dir: &Path) -> BTreeMap<String, Vec<u8>> {
    let mut files = BTreeMap::new();
    let mut folders = vec![dir.to_path_buf()];
    while let Some(folder) = folders.pop() {
        for entry in std::fs::read_dir(folder).unwrap() {
            let path = entry.unwrap().path();
            if path.is_dir() {
                folders.push(path);
                continue;
            }
            let relative = path.strip_prefix(dir).unwrap().to_str().unwrap();
            let key = relative.replace(std::path::MAIN_SEPARATOR, "/");
            files.insert(key, std::fs::read(&path).unwrap());
        }
    }
    files
}

/// The cloud holds `bytes` at `path` as `version`.
fn assert_row(lib: &LiveLibrary, path: &str, bytes: &[u8], version: u32) {
    let rows = lib.rows();
    let row = rows
        .get(path)
        .unwrap_or_else(|| panic!("no row for {path}"));
    assert!(!row.deleted, "{path} is a tombstone");
    assert_eq!(
        row.sha256.as_deref(),
        Some(sha256_hex(bytes).as_str()),
        "{path}"
    );
    assert_eq!(row.size, u64::try_from(bytes.len()).unwrap(), "{path}");
    assert_eq!(row.version, version, "{path}");
}

/// The two devices and the cloud's live rows hold the same files.
fn assert_converged(lib: &LiveLibrary, a: &Device, b: &Device) {
    let on_a = files_under(&a.file(""));
    assert_eq!(on_a, files_under(&b.file("")), "the devices differ");
    let live: BTreeMap<String, String> = lib
        .rows()
        .into_iter()
        .filter(|(_, row)| !row.deleted)
        .map(|(path, row)| (path, row.sha256.unwrap()))
        .collect();
    let hashed: BTreeMap<String, String> = on_a
        .iter()
        .map(|(path, bytes)| (path.clone(), sha256_hex(bytes)))
        .collect();
    assert_eq!(live, hashed, "the cloud differs from the devices");
}

fn create(lib: &LiveLibrary, a: &mut Device, b: &mut Device) {
    a.write("plan.md", "first\n");
    a.write("w/deep.md", "deep\r\nno final newline");
    a.write(UNICODE, "ünïcode");
    assert_eq!(a.settle().uploaded, 3);
    assert_row(lib, "plan.md", b"first\n", 1);
    assert_row(lib, "w/deep.md", b"deep\r\nno final newline", 1);
    assert_row(lib, UNICODE, "ünïcode".as_bytes(), 1);
    assert_eq!(b.settle().downloaded, 3);
    assert_converged(lib, a, b);
}

fn edit(lib: &LiveLibrary, a: &mut Device, b: &mut Device) {
    a.write("plan.md", "second\n");
    assert_eq!(a.settle().uploaded, 1);
    assert_row(lib, "plan.md", b"second\n", 2);
    assert_eq!(b.settle().downloaded, 1);
    assert_eq!(b.read("plan.md").as_deref(), Some("second\n"));
}

fn rename(lib: &LiveLibrary, a: &mut Device, b: &mut Device) {
    std::fs::rename(a.file("w/deep.md"), a.file("w/renamed.md")).unwrap();
    let report = a.settle();
    assert_eq!((report.uploaded, report.deleted_remote), (1, 1));
    let old = lib.rows().remove("w/deep.md").unwrap();
    assert!(old.deleted && old.sha256.is_none());
    assert_eq!((old.size, old.version), (0, 2));
    assert_row(lib, "w/renamed.md", b"deep\r\nno final newline", 1);
    let report = b.settle();
    assert_eq!((report.downloaded, report.trashed), (1, 1));
    assert_eq!(
        b.trash.list().unwrap().len(),
        1,
        "the old name is in the trash"
    );
    assert_converged(lib, a, b);
}

fn delete(lib: &LiveLibrary, a: &mut Device, b: &mut Device) {
    std::fs::remove_file(b.file(UNICODE)).unwrap();
    assert_eq!(b.settle().deleted_remote, 1);
    assert!(lib.rows()[UNICODE].deleted);
    assert_eq!(a.settle().trashed, 1);
    assert!(a.read(UNICODE).is_none());
    assert_converged(lib, a, b);
}

fn conflict(lib: &LiveLibrary, a: &mut Device, b: &mut Device) {
    a.write("plan.md", "from the laptop\n");
    b.write("plan.md", "from the desktop\n");
    assert_eq!(a.settle().uploaded, 1);
    let report = b.sync();
    let copy = conflict_name("plan.md", "desktop", &utc_minute(b.now_ms), 1);
    let names: Vec<&str> = report.conflicts.iter().map(|p| p.as_str()).collect();
    assert_eq!(names, [copy.as_str()]);
    assert_eq!(b.read(&copy).as_deref(), Some("from the laptop\n"));
    b.settle();
    a.settle();
    assert_eq!(a.read("plan.md").as_deref(), Some("from the desktop\n"));
    assert_row(lib, "plan.md", b"from the desktop\n", 4);
    assert_row(lib, &copy, b"from the laptop\n", 1);
    assert_converged(lib, a, b);
}

fn large(lib: &LiveLibrary, a: &mut Device, b: &mut Device) {
    let limit = noise(26_214_400);
    std::fs::write(a.file("limit.bin"), &limit).unwrap();
    assert_eq!(a.settle().uploaded, 1, "exactly 25 MiB goes up");
    assert_row(lib, "limit.bin", &limit, 1);
    assert_eq!(b.settle().downloaded, 1);
    assert!(std::fs::read(b.file("limit.bin")).unwrap() == limit);
    let over = std::fs::File::create(a.file("over.bin")).unwrap();
    over.set_len(26_214_401).unwrap();
    let report = a.sync();
    assert!(matches!(
        report.failed.as_slice(),
        [(path, Failure::Local(_))] if path.as_str() == "over.bin"
    ));
    assert!(!lib.rows().contains_key("over.bin"));
    std::fs::remove_file(a.file("over.bin")).unwrap();
}

#[test]
#[ignore = "talks to textcat's live cloud; set AURA_NOTES_LIVE_TOKEN"]
fn live_round_trip() {
    let Some(token) = live_token() else { return };
    let lib = LiveLibrary::create(&token);
    let mut a = lib.device(&token, "laptop");
    let mut b = lib.device(&token, "desktop");
    create(&lib, &mut a, &mut b);
    edit(&lib, &mut a, &mut b);
    rename(&lib, &mut a, &mut b);
    delete(&lib, &mut a, &mut b);
    conflict(&lib, &mut a, &mut b);
    large(&lib, &mut a, &mut b);
    assert_converged(&lib, &a, &b);
    lib.delete();
    assert_eq!(a.try_sync(), Err(CloudError::LibraryGone(lib.id.clone())));
}

#[test]
#[ignore = "talks to textcat's live cloud; set AURA_NOTES_LIVE_TOKEN"]
fn live_bad_token_signs_out() {
    let Some(token) = live_token() else { return };
    match live_cloud(&token).libraries() {
        Ok(_) => {}
        Err(CloudError::Offline(why)) => panic!("the cloud or zOS is down: {why}"),
        Err(other) => panic!("the real token doesn't work: {other}"),
    }
    let mut forged = token.clone();
    let last = forged.pop().unwrap();
    forged.push(if last == 'A' { 'B' } else { 'A' });
    for bad in ["garbage", forged.as_str()] {
        assert_eq!(live_cloud(bad).libraries(), Err(CloudError::SignedOut));
    }
}
