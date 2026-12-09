//! What sync leaves alone, as textcat does: folders it never walks,
//! dot-files, and files too large for the cloud.

use super::{library, Device, TOKEN};
use aura_store_notes::sync::stub::StubCloud;
use aura_store_notes::sync::Failure;

/// Just over the cloud's 25 MiB limit.
const TOO_LARGE: u64 = 26_214_401;

fn make_too_large(device: &Device, path: &str) {
    let file = std::fs::File::create(device.file(path)).unwrap();
    file.set_len(TOO_LARGE).unwrap();
}

fn upload_calls(stub: &StubCloud) -> usize {
    stub.state()
        .calls
        .iter()
        .filter(|c| c.contains("upload"))
        .count()
}

#[test]
fn skipped_folders_and_dot_files_never_go_up() {
    let stub = StubCloud::start(TOKEN).unwrap();
    let id = library(&stub);
    let mut a = Device::new(&stub, &id, "laptop");
    for path in [
        "node_modules/x.md",
        "target/debug/y.md",
        "w/node_modules/z.md",
        ".git/HEAD",
        ".hidden.md",
    ] {
        a.write(path, "not synced");
    }
    a.write("keep.md", "synced");
    a.write("w/keep.md", "synced too");
    assert_eq!(a.settle().uploaded, 2);
    for path in [
        "node_modules/x.md",
        "target/debug/y.md",
        "w/node_modules/z.md",
    ] {
        assert!(stub.row(&id, path).is_none(), "{path}");
    }
    assert!(stub.row(&id, "w/keep.md").is_some());
}

#[test]
fn a_file_the_scan_doesnt_walk_is_not_read_as_deleted() {
    let stub = StubCloud::start(TOKEN).unwrap();
    let id = library(&stub);
    for path in [".obsidian/app.json", "node_modules/pkg.json"] {
        stub.land_late(&id, path, b"{}", stub.reserve_seq());
    }
    let mut b = Device::new(&stub, &id, "desktop");
    assert_eq!(b.settle().downloaded, 2, "brought down, as textcat does");
    assert_eq!(b.read(".obsidian/app.json").as_deref(), Some("{}"));
    b.now_ms += 600_001;
    let report = b.settle();
    assert_eq!(report.deleted_remote, 0);
    for path in [".obsidian/app.json", "node_modules/pkg.json"] {
        assert!(!stub.row(&id, path).unwrap().deleted, "{path}");
    }
}

#[test]
fn a_file_over_the_limit_is_never_read_or_sent() {
    let stub = StubCloud::start(TOKEN).unwrap();
    let id = library(&stub);
    let mut a = Device::new(&stub, &id, "laptop");
    make_too_large(&a, "huge.bin");
    a.write("small.md", "s");
    let report = a.sync();
    assert_eq!(report.uploaded, 1);
    assert!(!report.rerun, "waits for the poll, like any refusal");
    assert!(
        matches!(
            report.failed.as_slice(),
            [(path, Failure::Local(why))] if path.as_str() == "huge.bin" && why.contains("limit")
        ),
        "{:?}",
        report.failed
    );
    assert!(stub.row(&id, "huge.bin").is_none());
    assert_eq!(upload_calls(&stub), 1, "only small.md was announced");
}

#[test]
fn a_file_over_the_limit_is_left_alone_when_the_cloud_changed_it() {
    let stub = StubCloud::start(TOKEN).unwrap();
    let id = library(&stub);
    let mut a = Device::new(&stub, &id, "laptop");
    let mut b = Device::new(&stub, &id, "desktop");
    a.write("big.bin", "v1");
    a.settle();
    b.settle();
    a.write("big.bin", "v2");
    a.settle();
    make_too_large(&b, "big.bin");
    let report = b.sync();
    assert!(report.conflicts.is_empty(), "no copy is made");
    assert_eq!((report.downloaded, report.uploaded), (0, 0));
    assert_eq!(
        std::fs::metadata(b.file("big.bin")).unwrap().len(),
        TOO_LARGE
    );
    let row = stub.row(&id, "big.bin").unwrap();
    assert_eq!(row.version, 2, "the cloud keeps the laptop's edit");
}
