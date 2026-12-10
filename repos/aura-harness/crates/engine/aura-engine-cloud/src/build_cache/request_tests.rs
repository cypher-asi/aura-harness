use super::*;
use crate::build_cache::key::BuildKey;

const COMMIT: &str = "0123456789abcdef0123456789abcdef01234567";

fn store() -> (tempfile::TempDir, CacheStore) {
    let dir = tempfile::tempdir().expect("tempdir");
    let store = CacheStore::open(&dir.path().join("builds")).expect("open");
    (dir, store)
}

/// Ask `store` for `key` at `requested_ms`, with `delta` written first as
/// a hub does; the request's id.
fn ask(store: &CacheStore, key: &BuildKey, delta: Option<&[u8]>, requested_ms: u64) -> String {
    let id = key.id();
    if let Some(delta) = delta {
        std::fs::write(store.dir().join(delta_path(&id)), delta).expect("delta");
    }
    let request = BuildRequest {
        key: key.clone(),
        bundle: false,
        requested_ms,
    };
    std::fs::write(
        store.dir().join(request_path(&id)),
        serde_json::to_vec(&request).expect("json"),
    )
    .expect("request");
    id
}

#[test]
fn pending_requests_come_oldest_first_and_finished_ones_drop_out() {
    let (_dir, store) = store();
    let late = ask(&store, &BuildKey::commit(COMMIT, "a"), None, 20);
    let early = ask(&store, &BuildKey::commit(COMMIT, "b"), None, 10);
    let ids: Vec<String> = store
        .pending_requests()
        .into_iter()
        .map(|(id, _)| id)
        .collect();
    assert_eq!(ids, [early.clone(), late.clone()]);
    let outcome = RequestOutcome::Built {
        build: "0123456789abcdef".into(),
    };
    store.finish_request(&early, &outcome).expect("finish");
    assert_eq!(store.request_outcome(&early), Some(outcome));
    let ids: Vec<String> = store
        .pending_requests()
        .into_iter()
        .map(|(id, _)| id)
        .collect();
    assert_eq!(ids, [late]);
}

#[test]
fn a_request_not_named_by_its_key_or_with_a_bad_key_fails_and_is_never_built() {
    let (_dir, store) = store();
    let key = BuildKey::commit(COMMIT, "a");
    let wrong = "fedcba9876543210";
    let request = BuildRequest {
        key: key.clone(),
        bundle: false,
        requested_ms: 1,
    };
    std::fs::write(
        store.dir().join(request_path(wrong)),
        serde_json::to_vec(&request).expect("json"),
    )
    .expect("write");
    let bad = BuildKey::commit("not a commit", "a");
    std::fs::write(
        store.dir().join(request_path(&bad.id())),
        serde_json::to_vec(&BuildRequest {
            key: bad.clone(),
            ..request
        })
        .expect("json"),
    )
    .expect("write");
    assert!(store.pending_requests().is_empty());
    for id in [wrong.to_string(), bad.id()] {
        assert!(
            matches!(
                store.request_outcome(&id),
                Some(RequestOutcome::Failed { .. })
            ),
            "{id}"
        );
    }
}

#[test]
fn a_delta_is_read_only_when_its_hash_is_the_keys_and_finishing_drops_it() {
    let (_dir, store) = store();
    let key = BuildKey::with_delta(COMMIT, b"the changes", "a");
    let id = ask(&store, &key, Some(b"the changes"), 1);
    let (_, request) = store.pending_requests().remove(0);
    assert_eq!(
        store.request_delta(&id, &request).expect("delta"),
        Some(b"the changes".to_vec())
    );
    std::fs::write(store.dir().join(delta_path(&id)), b"other changes").expect("swap");
    let err = store.request_delta(&id, &request).expect_err("refused");
    assert!(err.contains("blake3"), "{err}");
    store
        .finish_request(&id, &RequestOutcome::Failed { why: "x".into() })
        .expect("finish");
    assert!(!store.dir().join(delta_path(&id)).exists());
    let plain = BuildRequest {
        key: BuildKey::commit(COMMIT, "a"),
        bundle: false,
        requested_ms: 1,
    };
    assert_eq!(store.request_delta("x", &plain).expect("none"), None);
}
