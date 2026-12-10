//! Conflicts, settled as textcat settled them: this device's file keeps its
//! name, the cloud's becomes the copy.

use super::{library, text, Device, TOKEN};
use aura_store_notes::sync::stub::StubCloud;

const COPY: &str = "plan (conflict desktop 2026-10-11 1842).md";

/// `a` and `b` both changed `plan.md` after agreeing on "v1"; `a`'s
/// change landed first.
fn conflicted(stub: &StubCloud) -> (String, Device, Device) {
    let id = library(stub);
    let mut a = Device::new(stub, &id, "laptop");
    let mut b = Device::new(stub, &id, "desktop");
    a.write("plan.md", "v1");
    a.settle();
    b.settle();
    a.write("plan.md", "from the laptop");
    a.settle();
    b.write("plan.md", "from the desktop!");
    (id, a, b)
}

#[test]
fn a_conflict_keeps_this_devices_file_and_saves_the_clouds_beside_it() {
    let stub = StubCloud::start(TOKEN).unwrap();
    let (id, mut a, mut b) = conflicted(&stub);
    let report = b.sync();
    assert_eq!(
        report.conflicts,
        [aura_core_notes::NotePath::new(COPY).unwrap()]
    );
    assert!(report.rerun, "the copy goes up on the rerun");
    assert_eq!(b.read("plan.md").as_deref(), Some("from the desktop!"));
    assert_eq!(b.read(COPY).as_deref(), Some("from the laptop"));
    assert_eq!(
        text(&stub, &id, "plan.md").as_deref(),
        Some("from the desktop!"),
        "sent over the cloud's version in the same pass"
    );
    b.settle();
    assert_eq!(text(&stub, &id, COPY).as_deref(), Some("from the laptop"));
    a.settle();
    assert_eq!(a.read("plan.md").as_deref(), Some("from the desktop!"));
    assert_eq!(a.read(COPY).as_deref(), Some("from the laptop"));
}

#[test]
fn a_taken_copy_name_numbers_the_device_part() {
    let stub = StubCloud::start(TOKEN).unwrap();
    let (_, _, mut b) = conflicted(&stub);
    b.write(COPY, "something else");
    let report = b.sync();
    let second = "plan (conflict desktop 2 2026-10-11 1842).md";
    assert_eq!(
        report.conflicts,
        [aura_core_notes::NotePath::new(second).unwrap()]
    );
    assert_eq!(b.read(second).as_deref(), Some("from the laptop"));
    assert_eq!(b.read(COPY).as_deref(), Some("something else"));
}

#[test]
fn a_pass_cut_short_after_the_copy_makes_no_second_copy() {
    let stub = StubCloud::start(TOKEN).unwrap();
    let (_, _, mut b) = conflicted(&stub);
    // The copy was written but the base never saved (the process ended).
    let before = b.state.clone();
    b.sync();
    b.state = before;
    let report = b.settle();
    assert!(report.conflicts.is_empty() || report.conflicts[0].as_str() == COPY);
    assert!(!b
        .file("plan (conflict desktop 2 2026-10-11 1842).md")
        .exists());
    assert_eq!(b.read(COPY).as_deref(), Some("from the laptop"));
}

#[test]
fn both_sides_making_the_same_change_just_agree() {
    let stub = StubCloud::start(TOKEN).unwrap();
    let id = library(&stub);
    let mut a = Device::new(&stub, &id, "laptop");
    let mut b = Device::new(&stub, &id, "desktop");
    a.write("same.md", "same text");
    b.write("same.md", "same text");
    a.settle();
    let report = b.settle();
    assert!(report.conflicts.is_empty());
    assert_eq!(report.uploaded + report.downloaded, 0);
    assert_eq!(b.state.base.len(), 1);
}
