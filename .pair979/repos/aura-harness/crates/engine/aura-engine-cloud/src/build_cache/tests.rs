use super::fetch::{fetch_script, fetch_stdin, outcome, FetchMiss};
use super::store::{unpack, Published};
use super::*;

fn record(build: &str, published_ms: u64, used_ms: u64, packed_size: u64) -> BuildRecord {
    BuildRecord {
        build: build.to_string(),
        commit: format!("commit-{build}"),
        sha256: "0".repeat(64),
        size: packed_size * 2,
        packed_size,
        published_ms,
        used_ms,
        dir: "repos/aura-harness".to_string(),
        origin: BuildOrigin::Published,
        delta: None,
        toolchain: None,
        attestation: None,
    }
}

fn ids(index: &CacheIndex) -> Vec<&str> {
    let mut ids: Vec<&str> = index.builds.iter().map(|r| r.build.as_str()).collect();
    ids.sort_unstable();
    ids
}

#[test]
fn pruning_drops_the_least_recently_used_beyond_the_count() {
    let mut index = CacheIndex {
        builds: vec![
            record("a", 1, 10, 1),
            record("b", 2, 30, 1),
            record("c", 3, 20, 1),
            record("d", 4, 5, 1),
        ],
        building: None,
        ..CacheIndex::default()
    };
    let removed = prune(&mut index, 2, u64::MAX);
    // `d` is the newest, so it stays though it was used least; `b` is
    // the most recently used of the rest.
    assert_eq!(ids(&index), ["b", "d"]);
    let mut removed = removed;
    removed.sort_unstable();
    assert_eq!(removed, ["a", "c"]);
}

#[test]
fn pruning_keeps_the_packed_bytes_under_the_limit_and_always_the_newest() {
    let mut index = CacheIndex {
        builds: vec![
            record("a", 1, 50, 40),
            record("b", 2, 40, 40),
            record("c", 3, 1, 500),
        ],
        building: None,
        ..CacheIndex::default()
    };
    let removed = prune(&mut index, 10, 100);
    assert_eq!(ids(&index), ["c"], "the newest stays even when too big");
    assert_eq!(removed.len(), 2);

    let mut index = CacheIndex {
        builds: vec![record("a", 1, 50, 40), record("b", 2, 1, 40)],
        building: None,
        ..CacheIndex::default()
    };
    assert!(prune(&mut index, 10, 100).is_empty());
}

#[test]
fn a_corrupt_index_reads_as_empty() {
    assert_eq!(CacheIndex::parse(b"{not json"), CacheIndex::default());
    assert_eq!(CacheIndex::parse(b""), CacheIndex::default());
}

#[test]
fn a_build_is_found_by_its_commit_and_folder() {
    let index = CacheIndex {
        builds: vec![record("a", 1, 1, 1)],
        building: Some("next".into()),
        ..CacheIndex::default()
    };
    assert!(index.by_commit("commit-a", "repos/aura-harness/").is_some());
    assert!(index.by_commit("commit-a", "other").is_none());
    assert!(index.by_commit("commit-b", "repos/aura-harness").is_none());
    assert!(index.is_building("next"));
}

#[test]
fn a_capability_opens_its_own_build_alone() {
    let key = [7u8; 32];
    let other = [8u8; 32];
    let bearer = capability(&key, "0123456789abcdef");
    assert!(opens(&key, "0123456789abcdef", &bearer));
    assert!(!opens(&key, "fedcba9876543210", &bearer));
    assert!(!opens(&other, "0123456789abcdef", &bearer));
    assert!(!opens(&key, "0123456789abcdef", "not hex"));
}

#[test]
fn build_ids_and_hashes_are_checked_before_they_reach_a_shell() {
    assert!(is_build_id("0123456789abcdef"));
    assert!(!is_build_id("0123456789ABCDEF"));
    assert!(!is_build_id("../../etc/passwd"));
    assert!(is_sha256(&"a".repeat(64)));
    assert!(!is_sha256(&"a".repeat(63)));
}

#[test]
fn the_cache_folder_sits_next_to_the_runners_clone() {
    let spec = RunnerSpec {
        repository_id: None,
        repo: "/home/boxd/aura-queue/abcd1234/repo".into(),
        work: "/home/boxd/aura-queue/abcd1234/work".into(),
        remote: "origin".into(),
        owner: "runner:m".into(),
        checks: aura_exec_merge_queue::runner::CheckConfinement::Jail,
    };
    assert_eq!(
        cache_dir(&spec),
        PathBuf::from("/home/boxd/aura-queue/abcd1234/builds")
    );
    assert_eq!(
        sidecar_path(std::path::Path::new("/c/bin/aura")),
        PathBuf::from("/c/bin/aura.cache.json")
    );
}

#[test]
fn a_published_build_round_trips_through_the_store() {
    let dir = tempfile::tempdir().unwrap_or_else(|e| panic!("{e}"));
    let binary = dir.path().join("aura");
    std::fs::write(&binary, b"an aura build").unwrap_or_else(|e| panic!("{e}"));
    let store = CacheStore::open(&dir.path().join("builds")).unwrap_or_else(|e| panic!("{e}"));
    let record = store
        .publish(Published {
            commit: "c0ffee",
            dir: "repos/aura-harness",
            binary: &binary,
            now_ms: 5,
        })
        .unwrap_or_else(|e| panic!("{e}"));
    assert_eq!(record.build, crate::fleet::build_digest(b"an aura build"));
    assert_eq!(record.sha256, sha256_hex(b"an aura build"));
    assert_eq!(store.get(&record.build), Some(record.clone()));
    let packed = std::fs::read(store.packed_path(&record.build)).unwrap_or_else(|e| panic!("{e}"));
    assert_eq!(
        unpack(&packed, 1024).unwrap_or_else(|e| panic!("{e}")),
        b"an aura build"
    );
    store
        .touch(&record.build, 99)
        .unwrap_or_else(|e| panic!("{e}"));
    assert_eq!(store.get(&record.build).map(|r| r.used_ms), Some(99));
    store
        .set_building(Some("next"))
        .unwrap_or_else(|e| panic!("{e}"));
    assert!(store.index().is_building("next"));
    let again = CacheStore::open(store.dir()).unwrap_or_else(|e| panic!("{e}"));
    assert_eq!(again.key(), store.key(), "the key is kept");
}

#[test]
fn an_unpack_past_its_limit_fails() {
    let packed = super::store::pack(&[0u8; 4096]).unwrap_or_else(|e| panic!("{e}"));
    assert!(unpack(&packed, 100).is_err());
}

#[test]
fn the_fetch_script_refuses_unsafe_input_and_keeps_the_bearer_off_its_line() {
    let sha = "a".repeat(64);
    let script = fetch_script("https://runner.boxd.sh", "0123456789abcdef", &sha)
        .unwrap_or_else(|| panic!("a safe script"));
    assert!(script.contains("https://runner.boxd.sh/v1/builds/0123456789abcdef/packed"));
    assert!(script.contains("-H @-"));
    assert!(script.contains(&sha));
    assert!(fetch_script("https://x'; rm -rf /", "0123456789abcdef", &sha).is_none());
    assert!(fetch_script("http://plain", "0123456789abcdef", &sha).is_none());
    assert!(fetch_script("https://r", "nope", &sha).is_none());
    assert!(fetch_script("https://r", "0123456789abcdef", "nope").is_none());
    let bearer = capability(&[1; 32], "0123456789abcdef");
    assert!(!script.contains(&bearer));
    assert_eq!(
        fetch_stdin(&bearer),
        format!("Authorization: Bearer {bearer}\n").into_bytes()
    );
}

#[test]
fn a_fetchs_exit_says_why_it_missed() {
    let cases = [
        (0, "", Ok(())),
        (3, "http 404", Err(FetchMiss::NotCached("HTTP 404".into()))),
        (3, "http 401", Err(FetchMiss::NotCached("HTTP 401".into()))),
        (4, "", Err(FetchMiss::Unpack)),
        (5, "", Err(FetchMiss::HashMismatch)),
    ];
    for (code, stdout, want) in cases {
        assert_eq!(outcome(code, stdout, ""), want, "{code} {stdout}");
    }
    assert!(matches!(
        outcome(3, "http 000", "Connection timed out"),
        Err(FetchMiss::Download(why)) if why.contains("timed out")
    ));
    assert!(matches!(
        outcome(127, "", "curl: not found"),
        Err(FetchMiss::Failed(127, _))
    ));
}
