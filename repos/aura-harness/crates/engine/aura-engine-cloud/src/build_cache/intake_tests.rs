use super::*;
use crate::build_cache::store::{pack, Published};
use crate::build_cache::{CacheIndex, INDEX_FILE, INDEX_VERSION};

const BINARY: &[u8] = b"an aura build pushed from a laptop";

fn store() -> (tempfile::TempDir, CacheStore) {
    let dir = tempfile::tempdir().expect("tempdir");
    let store = CacheStore::open(&dir.path().join("builds")).expect("open");
    (dir, store)
}

/// Push `binary` into `store` as a hub does: the packed build, then its
/// manifest saying `sha256`; its build id.
fn push(store: &CacheStore, binary: &[u8], sha256: &str) -> String {
    let build = crate::fleet::build_digest(binary);
    let packed = pack(binary).expect("pack");
    std::fs::write(store.dir().join(incoming_packed(&build)), &packed).expect("write build");
    let manifest = PushedManifest {
        build: build.clone(),
        sha256: sha256.to_string(),
        packed_size: packed.len() as u64,
    };
    let json = serde_json::to_vec(&manifest).expect("json");
    std::fs::write(store.dir().join(incoming_manifest(&build)), json).expect("write manifest");
    build
}

fn incoming_is_empty(store: &CacheStore) -> bool {
    std::fs::read_dir(store.dir().join(INCOMING_FOLDER))
        .expect("incoming")
        .next()
        .is_none()
}

#[test]
fn a_pushed_build_is_taken_in_on_its_first_request_and_served_after() {
    let (_dir, store) = store();
    let build = push(&store, BINARY, &sha256_hex(BINARY));
    let record = store
        .take_pushed(&build, 42)
        .expect("taken in")
        .expect("a record");
    assert_eq!(record.origin, BuildOrigin::Pushed);
    assert_eq!(record.commit, "");
    assert_eq!(record.size, BINARY.len() as u64);
    let packed = std::fs::read(store.packed_path(&build)).expect("kept packed");
    assert_eq!(unpack(&packed, MAX_BINARY).expect("unpack"), BINARY);
    assert!(incoming_is_empty(&store), "the push is used up");
    assert_eq!(store.get(&build), Some(record.clone()));
    assert_eq!(store.take_pushed(&build, 99).expect("again"), Some(record));
}

#[test]
fn a_pushed_build_whose_digest_is_not_its_id_is_refused_and_deleted() {
    let (_dir, store) = store();
    let build = push(&store, BINARY, &sha256_hex(BINARY));
    // Another binary under the first one's name.
    let other = pack(b"something else").expect("pack");
    std::fs::write(store.dir().join(incoming_packed(&build)), &other).expect("write");
    let manifest = PushedManifest {
        build: build.clone(),
        sha256: sha256_hex(b"something else"),
        packed_size: other.len() as u64,
    };
    std::fs::write(
        store.dir().join(incoming_manifest(&build)),
        serde_json::to_vec(&manifest).expect("json"),
    )
    .expect("write");
    let err = store.take_pushed(&build, 1).expect_err("refused");
    assert!(err.to_string().contains("digest"), "{err}");
    assert!(incoming_is_empty(&store));
    assert_eq!(store.get(&build), None);
}

#[test]
fn a_pushed_build_whose_sha256_is_not_its_manifests_is_refused() {
    let (_dir, store) = store();
    let build = push(&store, BINARY, &"a".repeat(64));
    let err = store.take_pushed(&build, 1).expect_err("refused");
    assert!(err.to_string().contains("sha256"), "{err}");
    assert!(incoming_is_empty(&store));
}

#[test]
fn a_push_still_arriving_is_left_alone_and_the_index_stays_whole() {
    let (_dir, store) = store();
    let published = store.dir().join("published-aura");
    std::fs::write(&published, b"the runner's own build").expect("write");
    let before = store
        .publish(Published {
            commit: "c0ffee",
            dir: "repos/aura-harness",
            binary: &published,
            now_ms: 1,
        })
        .expect("publish");
    let build = push(&store, BINARY, &sha256_hex(BINARY));
    // Cut the upload short, as an interrupted push leaves it.
    let path = store.dir().join(incoming_packed(&build));
    let packed = std::fs::read(&path).expect("read");
    std::fs::write(&path, &packed[..packed.len() / 2]).expect("cut");
    assert_eq!(store.take_pushed(&build, 2).expect("not yet"), None);
    assert!(path.exists(), "left for the rest to arrive");
    assert_eq!(store.index().builds, vec![before]);
    std::fs::write(&path, &packed).expect("finish");
    assert!(store.take_pushed(&build, 3).expect("now").is_some());
}

#[test]
fn nothing_pushed_and_nothing_indexed_is_no_build() {
    let (_dir, store) = store();
    assert_eq!(store.take_pushed("0123456789abcdef", 1).expect("ok"), None);
    assert_eq!(store.take_pushed("../../etc/passwd", 1).expect("ok"), None);
}

#[test]
fn a_manifest_for_another_build_is_refused() {
    let (_dir, store) = store();
    let build = push(&store, BINARY, &sha256_hex(BINARY));
    let manifest = PushedManifest {
        build: "fedcba9876543210".into(),
        sha256: sha256_hex(BINARY),
        packed_size: 1,
    };
    std::fs::write(
        store.dir().join(incoming_manifest(&build)),
        serde_json::to_vec(&manifest).expect("json"),
    )
    .expect("write");
    assert!(store.take_pushed(&build, 1).is_err());
    assert!(incoming_is_empty(&store));
}

#[test]
fn the_index_is_written_as_version_2_and_a_version_1_index_still_reads() {
    let (_dir, store) = store();
    let build = push(&store, BINARY, &sha256_hex(BINARY));
    store
        .take_pushed(&build, 5)
        .expect("taken")
        .expect("record");
    let written = std::fs::read(store.dir().join(INDEX_FILE)).expect("index");
    let index = CacheIndex::parse(&written);
    assert_eq!(index.version, INDEX_VERSION);
    assert_eq!(
        CacheIndex::parse(&serde_json::to_vec(&index).expect("json")),
        index
    );

    let v1 = br#"{"builds":[{"build":"0123456789abcdef","commit":"c0ffee",
        "sha256":"00","size":2,"packed_size":1,"published_ms":1,"used_ms":1,
        "dir":"repos/aura-harness"}],"building":null}"#;
    let old = CacheIndex::parse(v1);
    assert_eq!(old.version, 1);
    assert_eq!(old.builds.len(), 1);
    assert_eq!(old.builds[0].origin, BuildOrigin::Published);
}
