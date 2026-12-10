use super::*;

fn file(version: i32, sha256: Option<&str>) -> NoteFile {
    NoteFile {
        path: "a.md".into(),
        sha256: sha256.map(str::to_owned),
        size: 1,
        version,
        seq: 1,
        updated_at_ms: 0,
    }
}

fn change(base_version: i32, sha256: Option<&str>) -> NoteChange {
    NoteChange {
        path: "a.md".into(),
        base_version,
        sha256: sha256.map(str::to_owned),
    }
}

#[test]
fn every_case_of_a_commit_is_decided() {
    let (live, tomb) = (file(3, Some("h")), file(4, None));
    let write = |version| Decision::Write { version };
    for (current, change, stored, decision) in [
        (None, change(0, Some("h")), true, write(1)),
        (None, change(0, Some("h")), false, Decision::MissingObject),
        (None, change(2, Some("h")), true, Decision::Conflict),
        (None, change(0, None), true, Decision::Nothing),
        (None, change(1, None), true, Decision::Conflict),
        (Some(&live), change(3, Some("h2")), true, write(4)),
        (Some(&live), change(2, Some("h2")), true, Decision::Conflict),
        (Some(&live), change(0, Some("h2")), true, Decision::Conflict),
        (Some(&live), change(3, None), false, write(4)),
        (Some(&tomb), change(4, Some("h")), true, write(5)),
        (Some(&tomb), change(4, None), true, write(5)),
        (
            Some(&live),
            change(3, Some("h2")),
            false,
            Decision::MissingObject,
        ),
    ] {
        assert_eq!(
            decide_commit(current, &change, stored),
            decision,
            "{current:?} {change:?} {stored}"
        );
    }
}
