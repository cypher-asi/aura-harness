//! The release feed store: round trips, idempotency, pages, the kind
//! filter and records due for a model.

use super::*;
use crate::RocksStore;
use tempfile::TempDir;

fn stores() -> Vec<(&'static str, ReleaseFeedStore, TempDir)> {
    [false, true]
        .into_iter()
        .map(|sealed| {
            let dir = TempDir::new().unwrap();
            let store = if sealed {
                let cipher = std::sync::Arc::new(crate::seal::SealCipher::new(&[7u8; 32]));
                RocksStore::open_sealed(dir.path(), false, Some(cipher)).unwrap()
            } else {
                RocksStore::open(dir.path(), false).unwrap()
            };
            let mode = if sealed { "sealed" } else { "plain" };
            (mode, ReleaseFeedStore::for_store(&store), dir)
        })
        .collect()
}

fn record(sha: &str, landed_ms: u64, kind: ReleaseKind) -> ReleaseRecord {
    ReleaseRecord {
        merge_commit: sha.to_string(),
        landed_ms,
        repo: "github.com/cypher-asi/aura-harness".to_string(),
        target: "main".to_string(),
        kind,
        title: format!("Change {sha}"),
        summary: "What changed.".to_string(),
        area: "chat".to_string(),
        pr: Some(1),
        branch: Some(format!("aura/{sha}-rus1")),
        author: Some("RUS1".to_string()),
        entry: None,
        classified: Classification::Llm {
            model: "haiku".to_string(),
            at_ms: landed_ms,
        },
        reclassify: None,
    }
}

fn pending(mut record: ReleaseRecord, attempts: u32, due_ms: u64) -> ReleaseRecord {
    record.classified = Classification::Fallback {
        reason: "backfill".to_string(),
    };
    record.reclassify = Some(Reclassify { attempts, due_ms });
    record
}

fn shas(page: &ReleaseFeedPage) -> Vec<&str> {
    page.records
        .iter()
        .map(|r| r.merge_commit.as_str())
        .collect()
}

#[test]
fn a_record_round_trips_sealed_and_plain() {
    for (mode, store, _dir) in stores() {
        let stored = pending(record("abcd01", 10, ReleaseKind::Fix), 2, 99);
        assert!(store.insert_new(&stored).unwrap(), "{mode}");
        assert_eq!(store.get("abcd01").unwrap(), Some(stored), "{mode}");
        assert_eq!(store.get("abcd02").unwrap(), None, "{mode}");
        assert_eq!(store.len().unwrap(), 1, "{mode}");
    }
}

#[test]
fn a_commit_is_stored_once_and_ids_that_arent_commits_are_refused() {
    let (_, store, _dir) = stores().remove(0);
    let first = record("abcd01", 10, ReleaseKind::Fix);
    assert!(store.insert_new(&first).unwrap());
    let mut again = first.clone();
    again.title = "Another title".to_string();
    assert!(!store.insert_new(&again).unwrap());
    assert_eq!(store.get("abcd01").unwrap(), Some(first));
    assert_eq!(store.len().unwrap(), 1);

    for bad in ["", "abc", "zzzz", "ab/cd", "../c/abcd"] {
        let refused = store.insert_new(&record(bad, 1, ReleaseKind::Fix));
        assert!(
            matches!(refused, Err(ReleaseFeedError::InvalidCommit(_))),
            "{bad}"
        );
    }
}

#[test]
fn pages_run_newest_first_through_the_cursor_without_repeats() {
    let (_, store, _dir) = stores().remove(1);
    // Two records land in the same millisecond: the commit breaks the tie.
    let landed = [
        ("aaaa01", 10),
        ("aaaa02", 30),
        ("aaaa03", 20),
        ("aaaa04", 30),
    ];
    for (sha, at) in landed {
        store
            .insert_new(&record(sha, at, ReleaseKind::Feature))
            .unwrap();
    }
    let mut query = ReleaseFeedQuery {
        limit: 3,
        ..ReleaseFeedQuery::default()
    };
    let first = store.page(&query).unwrap();
    assert_eq!(shas(&first), ["aaaa04", "aaaa02", "aaaa03"]);
    assert_eq!(first.next, Some(first.records[2].cursor()));

    query.before = first.next;
    let second = store.page(&query).unwrap();
    assert_eq!(shas(&second), ["aaaa01"]);
    assert_eq!(second.next, None);

    let all = store.page(&ReleaseFeedQuery::default()).unwrap();
    assert_eq!(all.records.len(), 4);
    assert_eq!(all.next, None);
}

#[test]
fn the_kind_filter_follows_a_reclassified_kind() {
    let (_, store, _dir) = stores().remove(0);
    store
        .insert_new(&record("bbbb01", 1, ReleaseKind::Fix))
        .unwrap();
    store
        .insert_new(&record("bbbb02", 2, ReleaseKind::Docs))
        .unwrap();
    store
        .insert_new(&pending(record("bbbb03", 3, ReleaseKind::Fix), 0, 5))
        .unwrap();
    let fixes = |store: &ReleaseFeedStore| {
        let page = store.page(&ReleaseFeedQuery::newest(Some(ReleaseKind::Fix)));
        shas(&page.unwrap())
            .iter()
            .map(ToString::to_string)
            .collect::<Vec<_>>()
    };
    assert_eq!(fixes(&store), ["bbbb03", "bbbb01"]);

    // A model reads the fallback as a feature: it leaves the fixes, and
    // waits no more.
    store
        .upsert(&record("bbbb03", 3, ReleaseKind::Feature))
        .unwrap();
    assert_eq!(fixes(&store), ["bbbb01"]);
    let features = store
        .page(&ReleaseFeedQuery::newest(Some(ReleaseKind::Feature)))
        .unwrap();
    assert_eq!(shas(&features), ["bbbb03"]);
    assert!(store.due(u64::MAX, 10).unwrap().is_empty());
    assert_eq!(
        store
            .page(&ReleaseFeedQuery::default())
            .unwrap()
            .records
            .len(),
        3
    );
    assert_eq!(store.len().unwrap(), 3);
}

#[test]
fn due_lists_the_longest_due_first_up_to_now() {
    let (_, store, _dir) = stores().remove(1);
    store
        .insert_new(&pending(record("cccc01", 1, ReleaseKind::Fix), 1, 300))
        .unwrap();
    store
        .insert_new(&pending(record("cccc02", 2, ReleaseKind::Fix), 0, 100))
        .unwrap();
    store
        .insert_new(&pending(record("cccc03", 3, ReleaseKind::Fix), 3, 900))
        .unwrap();
    store
        .insert_new(&record("cccc04", 4, ReleaseKind::Fix))
        .unwrap();

    let due: Vec<String> = store
        .due(300, 10)
        .unwrap()
        .into_iter()
        .map(|r| r.merge_commit)
        .collect();
    assert_eq!(due, ["cccc02", "cccc01"]);
    assert_eq!(store.due(300, 1).unwrap().len(), 1);
    assert!(store.due(99, 10).unwrap().is_empty());

    // Retried later: its old due row goes.
    store
        .upsert(&pending(record("cccc02", 2, ReleaseKind::Fix), 1, 1_000))
        .unwrap();
    let due = store.due(900, 10).unwrap();
    assert_eq!(due.len(), 2);
    assert_eq!(due[1].merge_commit, "cccc03");
}

#[test]
fn the_family_is_sealed_and_copied_by_the_migration() {
    assert!(crate::SEALED_VALUE_CFS.contains(&crate::cf::RELEASE_FEED));
    assert!(crate::migrate::ALL_CFS.contains(&crate::cf::RELEASE_FEED));
}
