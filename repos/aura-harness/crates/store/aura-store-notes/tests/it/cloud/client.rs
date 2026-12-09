//! The HTTP client against the stub, route by route.

use super::{client, client_with, library, TOKEN};
use aura_store_notes::sync::api::{ErrorCode, MAX_OBJECT_BYTES};
use aura_store_notes::sync::naming::sha256_hex;
use aura_store_notes::sync::stub::StubCloud;
use aura_store_notes::sync::wire::{CommitEntry, CommitResult, ObjectRef};
use aura_store_notes::sync::{CloudError, SyncCloud};

fn refused_code(error: CloudError) -> (u16, ErrorCode) {
    match error {
        CloudError::Refused { status, code, .. } => (status, code),
        other => panic!("not a refusal: {other:?}"),
    }
}

fn put_entry(path: &str, base_version: u32, bytes: &[u8]) -> CommitEntry {
    CommitEntry {
        path: path.into(),
        base_version,
        sha256: Some(sha256_hex(bytes)),
        deleted: false,
    }
}

fn delete_entry(path: &str, base_version: u32) -> CommitEntry {
    CommitEntry {
        path: path.into(),
        base_version,
        sha256: None,
        deleted: true,
    }
}

fn commit_one(cloud: &impl SyncCloud, id: &str, entry: CommitEntry) -> Vec<CommitResult> {
    cloud.commit(id, &[entry], Some("laptop")).unwrap()
}

/// Announce and PUT `bytes`.
fn store(cloud: &impl SyncCloud, bytes: &[u8]) {
    let object = ObjectRef {
        sha256: sha256_hex(bytes),
        size: bytes.len() as u64,
    };
    let targets = cloud.upload_urls(&[object]).unwrap();
    for target in targets {
        let results = cloud.put_blobs(&[(target, bytes.to_vec())]);
        assert!(results.iter().all(Result::is_ok), "{results:?}");
    }
}

#[test]
fn libraries_are_listed_by_name_suffixed_when_taken_and_named_by_the_rules() {
    let stub = StubCloud::start(TOKEN).unwrap();
    let cloud = client(&stub);
    assert_eq!(cloud.create_library(" Notes ").unwrap().name, "Notes");
    assert_eq!(cloud.create_library("Notes").unwrap().name, "Notes (2)");
    cloud.create_library("Archive").unwrap();
    let names: Vec<String> = cloud
        .libraries()
        .unwrap()
        .into_iter()
        .map(|l| l.name)
        .collect();
    assert_eq!(names, ["Archive", "Notes", "Notes (2)"]);
    let bad = cloud.create_library("a/b").unwrap_err();
    assert_eq!(refused_code(bad), (400, ErrorCode::Invalid));
    for _ in 3..=50 {
        cloud.create_library("Notes").unwrap();
    }
    let full = cloud.create_library("Notes").unwrap_err();
    assert_eq!(refused_code(full), (409, ErrorCode::NameTaken));
    let stub_state = stub.state();
    assert!(stub_state
        .devices
        .iter()
        .all(|d| d.as_deref() == Some("a1b2c3d4e5f6a1b2c3d4e5f6")));
}

#[test]
fn a_refused_token_is_signed_out_and_another_users_library_is_gone() {
    let stub = StubCloud::start(TOKEN).unwrap();
    let id = library(&stub);
    assert_eq!(
        client_with(&stub, "stale").libraries(),
        Err(CloudError::SignedOut)
    );
    stub.state().tokens.insert("other".into());
    let other = client_with(&stub, "other");
    assert_eq!(
        other.changes(&id, 0),
        Err(CloudError::LibraryGone(id.clone()))
    );
    client(&stub).delete_library(&id).unwrap();
    assert_eq!(
        client(&stub).changes(&id, 0),
        Err(CloudError::LibraryGone(id))
    );
}

#[test]
fn versions_tombstones_and_re_creation_follow_the_write_rules() {
    let stub = StubCloud::start(TOKEN).unwrap();
    let id = library(&stub);
    let cloud = client(&stub);
    store(&cloud, b"one");
    let first = commit_one(&cloud, &id, put_entry("a.md", 0, b"one"));
    assert!(matches!(first[..], [CommitResult::Ok { version: 1, .. }]));
    let again = commit_one(&cloud, &id, put_entry("a.md", 0, b"one"));
    let CommitResult::Conflict {
        current: Some(current),
        ..
    } = &again[0]
    else {
        panic!("{again:?}");
    };
    assert_eq!(current.version, 1);
    let unknown = commit_one(&cloud, &id, delete_entry("never.md", 0));
    assert!(matches!(
        unknown[..],
        [CommitResult::Ok {
            version: 0,
            seq: 0,
            ..
        }]
    ));
    let gone = commit_one(&cloud, &id, delete_entry("a.md", 1));
    assert!(matches!(gone[..], [CommitResult::Ok { version: 2, .. }]));
    let row = stub.row(&id, "a.md").unwrap();
    assert!(row.deleted && row.sha256.is_none() && row.size == 0);
    let over_tombstone = commit_one(&cloud, &id, put_entry("a.md", 0, b"one"));
    assert!(matches!(
        over_tombstone[..],
        [CommitResult::Conflict { .. }]
    ));
    let back = commit_one(&cloud, &id, put_entry("a.md", 2, b"one"));
    assert!(matches!(back[..], [CommitResult::Ok { version: 3, .. }]));
    assert_eq!(
        stub.state().device_names.last().map(String::as_str),
        Some("laptop")
    );
}

#[test]
fn an_unannounced_object_is_missing_and_a_bad_entry_stops_the_batch_midway() {
    let stub = StubCloud::start(TOKEN).unwrap();
    let id = library(&stub);
    let cloud = client(&stub);
    let missing = cloud
        .commit(&id, &[put_entry("a.md", 0, b"never sent")], None)
        .unwrap();
    assert!(matches!(missing[..], [CommitResult::MissingObject { .. }]));
    store(&cloud, b"x");
    let batch = [put_entry("ok.md", 0, b"x"), put_entry("../bad.md", 0, b"x")];
    let error = cloud.commit(&id, &batch, None).unwrap_err();
    assert_eq!(refused_code(error), (400, ErrorCode::Invalid));
    assert!(stub.row(&id, "ok.md").is_some(), "the entry before landed");
}

#[test]
fn objects_over_the_limit_or_the_quota_are_refused_with_413() {
    let stub = StubCloud::start(TOKEN).unwrap();
    let cloud = client(&stub);
    let huge = ObjectRef {
        sha256: sha256_hex(b"huge"),
        size: MAX_OBJECT_BYTES + 1,
    };
    let error = cloud.upload_urls(&[huge]).unwrap_err();
    assert_eq!(refused_code(error), (413, ErrorCode::TooLarge));
    stub.state().quota = 4;
    let object = ObjectRef {
        sha256: sha256_hex(b"five!"),
        size: 5,
    };
    let error = cloud.upload_urls(&[object]).unwrap_err();
    assert_eq!(refused_code(error), (413, ErrorCode::QuotaExceeded));
}

#[test]
fn objects_held_already_need_no_upload_and_unknown_ones_cant_be_downloaded() {
    let stub = StubCloud::start(TOKEN).unwrap();
    let id = library(&stub);
    let cloud = client(&stub);
    store(&cloud, b"held");
    cloud
        .commit(&id, &[put_entry("a.md", 0, b"held")], None)
        .unwrap();
    let held = ObjectRef {
        sha256: sha256_hex(b"held"),
        size: 4,
    };
    assert_eq!(cloud.upload_urls(&[held]).unwrap(), []);
    let hashes = [sha256_hex(b"held"), sha256_hex(b"nobody")];
    assert!(matches!(
        cloud.download_urls(&hashes),
        Err(CloudError::MissingObject(_))
    ));
    let targets = cloud.download_urls(&hashes[..1]).unwrap();
    let bytes = cloud.get_blobs(&targets);
    assert_eq!(bytes, [Ok(b"held".to_vec())]);
}

#[test]
fn the_feed_pages_by_limit_oldest_first() {
    let stub = StubCloud::start(TOKEN).unwrap();
    let id = library(&stub);
    let cloud = client(&stub).with_page_limit(2);
    store(&cloud, b"x");
    let entries: Vec<CommitEntry> = (0..5)
        .map(|n| put_entry(&format!("{n}.md"), 0, b"x"))
        .collect();
    cloud.commit(&id, &entries, None).unwrap();
    let first = cloud.changes(&id, 0).unwrap();
    assert_eq!((first.entries.len(), first.more), (2, true));
    assert_eq!(first.cursor, first.entries[1].seq);
    let rest = cloud.changes(&id, first.cursor).unwrap();
    assert!(rest.entries.iter().all(|e| e.seq > first.cursor));
    let last = cloud.changes(&id, u64::MAX).unwrap();
    assert_eq!(
        (last.entries.len(), last.cursor, last.more),
        (0, u64::MAX, false)
    );
}
