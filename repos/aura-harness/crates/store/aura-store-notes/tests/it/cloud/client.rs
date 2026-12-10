//! The HTTP client against the stub, route by route.

use super::{client, client_with, library, TOKEN};
use aura_store_notes::sync::api::ErrorCode;
use aura_store_notes::sync::naming::sha256_hex;
use aura_store_notes::sync::stub::StubCloud;
use aura_store_notes::sync::wire::{CommitEntry, CommitResult};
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
    cloud.commit(id, &[entry]).unwrap()
}

/// Keep `bytes` in the cloud.
fn store(cloud: &impl SyncCloud, bytes: &[u8]) {
    let results = cloud.put_objects(&[(sha256_hex(bytes), bytes.to_vec())]);
    assert!(results.iter().all(Result::is_ok), "{results:?}");
}

#[test]
fn libraries_are_found_or_made_by_name_and_named_by_the_rules() {
    let stub = StubCloud::start(TOKEN).unwrap();
    let cloud = client(&stub);
    let made = cloud.create_library(" Notes ").unwrap();
    assert_eq!(made.name, "Notes");
    assert_eq!(cloud.create_library("Notes").unwrap(), made, "found again");
    cloud.create_library("Archive").unwrap();
    let names: Vec<String> = cloud
        .libraries()
        .unwrap()
        .into_iter()
        .map(|l| l.name)
        .collect();
    assert_eq!(names, ["Archive", "Notes"]);
    let bad = cloud.create_library("a/b").unwrap_err();
    assert_eq!(refused_code(bad), (400, ErrorCode::Invalid));
}

#[test]
fn a_refused_token_is_signed_out_and_another_users_notes_are_out_of_reach() {
    let stub = StubCloud::start(TOKEN).unwrap();
    let id = library(&stub);
    store(&client(&stub), b"mine");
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
    assert_eq!(
        other.commit(&id, &[delete_entry("a.md", 0)]),
        Err(CloudError::LibraryGone(id))
    );
    assert!(other.libraries().unwrap().is_empty());
    let hash = sha256_hex(b"mine");
    assert!(matches!(
        &other.get_objects(std::slice::from_ref(&hash))[..],
        [Err(CloudError::MissingObject(_))]
    ));
    assert_eq!(
        other.missing_objects(std::slice::from_ref(&hash)).unwrap(),
        [hash]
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
}

#[test]
fn unknown_contents_are_missing_and_a_bad_entry_refuses_the_whole_batch() {
    let stub = StubCloud::start(TOKEN).unwrap();
    let id = library(&stub);
    let cloud = client(&stub);
    let missing = commit_one(&cloud, &id, put_entry("a.md", 0, b"never sent"));
    assert!(matches!(missing[..], [CommitResult::MissingObject { .. }]));
    store(&cloud, b"x");
    let batch = [
        put_entry("good.md", 0, b"x"),
        put_entry("../bad.md", 0, b"x"),
    ];
    let refused = cloud.commit(&id, &batch).unwrap_err();
    assert_eq!(refused_code(refused), (400, ErrorCode::Invalid));
    assert!(stub.row(&id, "good.md").is_none(), "all or nothing");
}

#[test]
fn contents_are_checked_against_their_hash_the_limit_and_the_quota() {
    let stub = StubCloud::start(TOKEN).unwrap();
    let cloud = client(&stub);
    let wrong = cloud.put_objects(&[(sha256_hex(b"this"), b"that".to_vec())]);
    let [Err(wrong)] = &wrong[..] else {
        panic!("{wrong:?}");
    };
    assert_eq!(refused_code(wrong.clone()), (400, ErrorCode::HashMismatch));
    stub.state().object_limit = 3;
    let big = cloud.put_objects(&[(sha256_hex(b"four"), b"four".to_vec())]);
    let [Err(big)] = &big[..] else {
        panic!("{big:?}");
    };
    assert_eq!(refused_code(big.clone()), (413, ErrorCode::TooLarge));
    stub.state().object_limit = 100;
    stub.state().quota = 5;
    store(&cloud, b"abc");
    let over = cloud.put_objects(&[(sha256_hex(b"xyz"), b"xyz".to_vec())]);
    let [Err(over)] = &over[..] else {
        panic!("{over:?}");
    };
    assert_eq!(refused_code(over.clone()), (413, ErrorCode::QuotaExceeded));
}

#[test]
fn contents_held_already_are_not_missing_and_unknown_ones_cant_be_read() {
    let stub = StubCloud::start(TOKEN).unwrap();
    let cloud = client(&stub);
    store(&cloud, b"held");
    store(&cloud, b"held");
    let hashes = [sha256_hex(b"held"), sha256_hex(b"nobody")];
    assert_eq!(
        cloud.missing_objects(&hashes).unwrap(),
        [sha256_hex(b"nobody")]
    );
    let read = cloud.get_objects(&hashes);
    assert_eq!(read[0], Ok(b"held".to_vec()));
    assert!(matches!(read[1], Err(CloudError::MissingObject(_))));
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
    cloud.commit(&id, &entries).unwrap();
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
