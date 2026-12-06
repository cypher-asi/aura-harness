//! Packing a project with no commit yet: its members start from the start
//! commit, which their snapshot already holds.

use super::*;
use crate::test_git::git;

#[test]
fn a_project_with_no_commit_packs_the_start_commit_and_nothing_else() {
    let dir = tempfile::tempdir().expect("tempdir");
    git(dir.path(), &["init", "-q"]);
    // Work in the folder stays on the hub: it is never compared or sent.
    std::fs::write(dir.path().join("draft.rs"), "fn draft() {}").expect("write");
    let start = delta::start_commit(dir.path()).expect("start commit");

    let packed = pack_project(dir.path(), &start, None).expect("pack");
    assert_eq!(packed.head, start);
    assert!(packed.bundle.is_none(), "the snapshot holds it already");
    assert_eq!(packed.changed, 0);

    // A clean start whose target the hub has never fetched does the same.
    let packed = pack_project(dir.path(), &start, Some("refs/remotes/origin/main")).expect("pack");
    assert_eq!((packed.head.as_str(), packed.changed), (start.as_str(), 0));
    assert!(packed.bundle.is_none());
}

#[test]
fn a_project_with_no_commit_bundles_the_start_commit_for_another_snapshot() {
    let dir = tempfile::tempdir().expect("tempdir");
    git(dir.path(), &["init", "-q"]);
    let other = "e91dfbe90eb7b51f7b0459ce0c829d439a150396";
    let packed = pack_project(dir.path(), other, None).expect("pack");
    assert_eq!(packed.head, delta::start_commit(dir.path()).expect("start"));
    let bundle = packed.bundle.expect("the start commit, bundled");
    assert!(bundle.starts_with(b"# v2 git bundle"));
}
