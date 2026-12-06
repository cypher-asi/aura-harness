use super::*;
use aura_store_db::release_feed::{
    Classification, Reclassify, ReleaseFeedStore, ReleaseKind, ReleaseRecord,
};
use aura_store_db::SealCipher;

fn sealed_store() -> (tempfile::TempDir, Arc<RocksStore>) {
    let dir = tempfile::tempdir().unwrap();
    let cipher = Arc::new(SealCipher::new(&[3; 32]));
    let store = RocksStore::open_sealed(dir.path().join("db"), false, Some(cipher)).unwrap();
    (dir, Arc::new(store))
}

/// A fallback record waiting for a model, so it has every index row.
fn record(sha: &str, landed_ms: u64) -> ReleaseRecord {
    ReleaseRecord {
        merge_commit: sha.to_string(),
        landed_ms,
        repo: "github.com/cypher-asi/aura-harness".to_string(),
        target: "main".to_string(),
        kind: ReleaseKind::Fix,
        title: format!("Change {sha}"),
        summary: "What changed.".to_string(),
        area: "chat".to_string(),
        pr: Some(7),
        branch: Some(format!("aura/{sha}-rus1")),
        author: Some("RUS1".to_string()),
        entry: Some("q1".to_string()),
        classified: Classification::Fallback {
            reason: "backfill".to_string(),
        },
        reclassify: Some(Reclassify {
            attempts: 0,
            due_ms: landed_ms + 60_000,
        }),
    }
}

fn record_of(row: &LocalRow) -> ReleaseRecord {
    serde_json::from_slice(&row.plain).unwrap()
}

#[test]
fn each_record_is_one_row_keyed_by_its_merge_commit() {
    let (_dir, store) = sealed_store();
    let feed = ReleaseFeedStore::for_store(&store);
    let (one, two) = (record("abcd01", 10), record("abcd02", 20));
    assert!(feed.insert_new(&one).unwrap());
    assert!(feed.insert_new(&two).unwrap());

    let rows = ReleaseFeed::new(Arc::clone(&store)).rows().unwrap();
    assert_eq!(rows.len(), 2, "the index rows are not listed");
    assert!(rows.iter().all(|row| row.table == RELEASE_FEED));
    let keys: Vec<&[u8]> = rows.iter().map(|row| row.key.as_slice()).collect();
    assert_eq!(keys, [&b"c/abcd01"[..], b"c/abcd02"]);
    assert_eq!(record_of(&rows[0]), one, "bodies are opened");
    assert_eq!(record_of(&rows[1]), two);
}

#[test]
fn a_reclassified_record_stays_one_row_with_its_new_body() {
    let (_dir, store) = sealed_store();
    let feed = ReleaseFeedStore::for_store(&store);
    let fallback = record("abcd01", 10);
    feed.insert_new(&fallback).unwrap();
    let mut answered = fallback;
    answered.kind = ReleaseKind::Feature;
    answered.title = "Pages load faster".to_string();
    answered.classified = Classification::Llm {
        model: "haiku".to_string(),
        at_ms: 30,
    };
    answered.reclassify = None;
    feed.upsert(&answered).unwrap();

    let rows = ReleaseFeed::new(Arc::clone(&store)).rows().unwrap();
    assert_eq!(rows.len(), 1);
    assert_eq!(rows[0].key, b"c/abcd01");
    assert_eq!(record_of(&rows[0]), answered);
}

#[test]
fn an_empty_feed_has_no_rows() {
    let (_dir, store) = sealed_store();
    assert!(ReleaseFeed::new(store).rows().unwrap().is_empty());
}

#[test]
fn a_secondary_lists_the_same_rows() {
    let (dir, store) = sealed_store();
    let feed = ReleaseFeedStore::for_store(&store);
    feed.insert_new(&record("abcd01", 10)).unwrap();
    feed.insert_new(&record("abcd02", 20)).unwrap();
    let scratch = tempfile::tempdir().unwrap();
    let cipher = store.cipher().cloned();
    let secondary =
        RocksStore::open_secondary(dir.path().join("db"), scratch.path(), cipher).unwrap();

    let from_primary = ReleaseFeed::new(Arc::clone(&store)).rows().unwrap();
    let from_secondary = ReleaseFeed::new(Arc::new(secondary)).rows().unwrap();
    assert_eq!(from_primary.len(), 2);
    assert_eq!(from_primary, from_secondary);
}
