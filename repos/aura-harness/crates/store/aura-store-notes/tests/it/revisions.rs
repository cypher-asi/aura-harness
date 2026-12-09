use crate::support::note;
use aura_core_notes::limits::{REVISIONS_KEPT, REVISION_INTERVAL};
use aura_store_notes::revisions::{RevisionReason, Revisions};

#[test]
fn revisions_keep_texts_newest_first_without_repeats() {
    let dir = tempfile::tempdir().unwrap();
    let revisions = Revisions::open(dir.path()).unwrap();
    let a = note("a.md");
    let first = revisions
        .take(&a, "one", RevisionReason::Typing, 10)
        .unwrap();
    let same = revisions
        .take(&a, "one", RevisionReason::SidekickEdit, 20)
        .unwrap();
    assert_eq!(first, same, "the same text is kept once");
    revisions
        .take(&a, "two", RevisionReason::SidekickEdit, 30)
        .unwrap();
    let list = revisions.list(&a).unwrap();
    assert_eq!(list.iter().map(|r| r.at_ms).collect::<Vec<_>>(), [30, 10]);
    assert_eq!(revisions.text(&a, 10).unwrap(), "one");
    assert!(revisions.text(&a, 11).is_err());
}

#[test]
fn only_the_newest_fifty_are_kept() {
    let dir = tempfile::tempdir().unwrap();
    let revisions = Revisions::open(dir.path()).unwrap();
    let a = note("a.md");
    for n in 0..60_u64 {
        revisions
            .take(&a, &format!("v{n}"), RevisionReason::Typing, n)
            .unwrap();
    }
    let list = revisions.list(&a).unwrap();
    assert_eq!(list.len(), REVISIONS_KEPT);
    assert_eq!(list.last().unwrap().at_ms, 10);
    assert_eq!(revisions.text(&a, 59).unwrap(), "v59");
}

#[test]
fn a_typing_revision_waits_ten_minutes() {
    let dir = tempfile::tempdir().unwrap();
    let revisions = Revisions::open(dir.path()).unwrap();
    let a = note("a.md");
    assert!(revisions.typing_due(&a, 0).unwrap());
    revisions
        .take(&a, "x", RevisionReason::Typing, 1_000)
        .unwrap();
    let interval = u64::try_from(REVISION_INTERVAL.as_millis()).unwrap();
    assert!(!revisions.typing_due(&a, 1_000 + interval - 1).unwrap());
    assert!(revisions.typing_due(&a, 1_000 + interval).unwrap());
}

#[test]
fn revisions_follow_a_rename() {
    let dir = tempfile::tempdir().unwrap();
    let revisions = Revisions::open(dir.path()).unwrap();
    revisions
        .take(&note("a.md"), "x", RevisionReason::Typing, 1)
        .unwrap();
    assert_eq!(revisions.rename(&note("a.md"), &note("b.md")).unwrap(), 1);
    assert!(revisions.list(&note("a.md")).unwrap().is_empty());
    assert_eq!(revisions.text(&note("b.md"), 1).unwrap(), "x");
}

#[test]
fn revisions_follow_a_moved_folder() {
    let dir = tempfile::tempdir().unwrap();
    let revisions = Revisions::open(dir.path()).unwrap();
    for p in ["f/a.md", "f/g/b.md", "fa.md"] {
        revisions
            .take(&note(p), p, RevisionReason::Typing, 1)
            .unwrap();
    }
    assert_eq!(revisions.rename(&note("f"), &note("h")).unwrap(), 2);
    assert_eq!(revisions.text(&note("h/g/b.md"), 1).unwrap(), "f/g/b.md");
    assert_eq!(revisions.text(&note("fa.md"), 1).unwrap(), "fa.md");
}
