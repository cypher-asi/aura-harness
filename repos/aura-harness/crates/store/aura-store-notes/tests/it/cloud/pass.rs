//! Whole passes between two devices through the stub.

use super::{client, client_with, library, text, Device, TOKEN};
use aura_store_notes::sync::stub::StubCloud;
use aura_store_notes::sync::CloudError;

fn pair(stub: &StubCloud) -> (String, Device, Device) {
    let id = library(stub);
    let a = Device::new(stub, &id, "laptop");
    let b = Device::new(stub, &id, "desktop");
    (id, a, b)
}

#[test]
fn files_reach_the_other_device_and_a_quiet_pass_only_reads_the_feed() {
    let stub = StubCloud::start(TOKEN).unwrap();
    let (id, mut a, mut b) = pair(&stub);
    a.write("plan.md", "first");
    a.write("w/deep.md", "deep");
    let first = a.settle();
    assert_eq!(first.uploaded, 2);
    assert!(first.full_read, "a cursor of 0 reads in full");
    assert_eq!(text(&stub, &id, "w/deep.md").as_deref(), Some("deep"));
    assert_eq!(b.settle().downloaded, 2);
    assert_eq!(b.read("plan.md").as_deref(), Some("first"));
    stub.state().calls.clear();
    let quiet = b.sync();
    assert_eq!(
        (quiet.uploaded, quiet.downloaded, quiet.full_read),
        (0, 0, false)
    );
    let calls = stub.state().calls.clone();
    assert!(
        calls.iter().all(|c| c.starts_with("GET changes")),
        "{calls:?}"
    );
}

#[test]
fn an_edit_goes_each_way() {
    let stub = StubCloud::start(TOKEN).unwrap();
    let (id, mut a, mut b) = pair(&stub);
    a.write("a.md", "v1");
    a.settle();
    b.settle();
    b.write("a.md", "v2 from b");
    assert_eq!(b.settle().uploaded, 1);
    assert_eq!(stub.row(&id, "a.md").unwrap().version, 2);
    assert_eq!(a.settle().downloaded, 1);
    assert_eq!(a.read("a.md").as_deref(), Some("v2 from b"));
}

#[test]
fn a_tombstone_moves_the_file_to_the_trash_and_the_path_can_come_back() {
    let stub = StubCloud::start(TOKEN).unwrap();
    let (id, mut a, mut b) = pair(&stub);
    a.write("a.md", "doomed");
    a.settle();
    b.settle();
    std::fs::remove_file(a.file("a.md")).unwrap();
    assert_eq!(a.settle().deleted_remote, 1);
    assert!(stub.row(&id, "a.md").unwrap().deleted);
    assert_eq!(b.settle().trashed, 1);
    assert!(b.read("a.md").is_none());
    assert_eq!(b.trash.list().unwrap().len(), 1, "kept in the trash");
    b.write("a.md", "reborn");
    assert_eq!(b.settle().uploaded, 1);
    let row = stub.row(&id, "a.md").unwrap();
    assert_eq!((row.deleted, row.version), (false, 3));
    a.settle();
    assert_eq!(a.read("a.md").as_deref(), Some("reborn"));
}

#[test]
fn an_edit_beats_a_delete() {
    let stub = StubCloud::start(TOKEN).unwrap();
    let (id, mut a, mut b) = pair(&stub);
    a.write("a.md", "v1");
    a.settle();
    b.settle();
    std::fs::remove_file(a.file("a.md")).unwrap();
    a.settle();
    b.write("a.md", "kept by b");
    b.settle();
    assert_eq!(text(&stub, &id, "a.md").as_deref(), Some("kept by b"));
    a.settle();
    assert_eq!(a.read("a.md").as_deref(), Some("kept by b"));
}

#[test]
fn a_missing_object_reruns_and_lands_on_the_rerun() {
    let stub = StubCloud::start(TOKEN).unwrap();
    let (id, mut a, _) = pair(&stub);
    a.write("a.md", "lost once");
    stub.state().drop_puts = true;
    let report = a.sync();
    assert!(report.rerun, "missing_object reruns soon");
    assert_eq!(report.uploaded, 0);
    assert!(stub.row(&id, "a.md").is_none());
    stub.state().drop_puts = false;
    assert_eq!(a.settle().uploaded, 1);
    assert_eq!(text(&stub, &id, "a.md").as_deref(), Some("lost once"));
}

#[test]
fn a_full_read_every_ten_minutes_catches_a_row_below_the_cursor() {
    let stub = StubCloud::start(TOKEN).unwrap();
    let (id, mut a, mut b) = pair(&stub);
    let slow = stub.reserve_seq();
    a.write("fast.md", "fast");
    a.settle();
    b.settle();
    stub.land_late(&id, "late.md", b"late", slow);
    b.now_ms += 60_000;
    let incremental = b.settle();
    assert!(!incremental.full_read);
    assert!(b.read("late.md").is_none(), "below the cursor: missed");
    b.now_ms += 600_001;
    let full = b.settle();
    assert!(full.full_read);
    assert_eq!(b.read("late.md").as_deref(), Some("late"));
}

#[test]
fn many_files_come_down_across_pages() {
    let stub = StubCloud::start(TOKEN).unwrap();
    let id = library(&stub);
    let mut a = Device::new(&stub, &id, "laptop");
    for n in 0..7 {
        a.write(&format!("{n}.md"), &format!("note {n}"));
    }
    a.settle();
    let mut b = Device::with_cloud(client(&stub).with_page_limit(3), &id, "desktop");
    assert_eq!(b.settle().downloaded, 7);
    let pages = stub
        .state()
        .calls
        .iter()
        .filter(|c| c.starts_with("GET changes"))
        .count();
    assert!(pages >= 3, "{pages} pages");
}

#[test]
fn a_missing_root_is_skipped_not_read_as_everything_deleted() {
    let stub = StubCloud::start(TOKEN).unwrap();
    let (id, mut a, _) = pair(&stub);
    a.write("a.md", "safe");
    a.settle();
    std::fs::remove_dir_all(a.file("")).unwrap();
    let report = a.sync();
    assert!(report.root_missing);
    assert!(!stub.row(&id, "a.md").unwrap().deleted);
}

#[test]
fn signing_out_ends_the_pass() {
    let stub = StubCloud::start(TOKEN).unwrap();
    let id = library(&stub);
    let mut device = Device::with_cloud(client_with(&stub, "expired"), &id, "laptop");
    device.write("a.md", "x");
    assert_eq!(device.try_sync(), Err(CloudError::SignedOut));
}

#[test]
fn a_file_over_the_quota_fails_alone_and_the_rest_goes_up() {
    let stub = StubCloud::start(TOKEN).unwrap();
    let (id, mut a, _) = pair(&stub);
    a.write("small.md", "s");
    a.settle();
    stub.state().quota = 3;
    a.write("big.md", "far too big for the quota");
    let report = a.sync();
    assert_eq!(report.failed.len(), 1);
    assert!(!report.rerun, "a refusal waits for the poll");
    assert!(stub.row(&id, "big.md").is_none());
    assert!(stub.row(&id, "small.md").is_some());
}
