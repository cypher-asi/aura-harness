use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Duration;

use super::*;
use crate::build_cache::store::{pack, Published};
use crate::build_cache::CacheStore;
use crate::fake::FakeProvider;
use crate::test_git::git;

pub(super) const REPO: &str = "o/r";
pub(super) const INSTALL: &str = "inst01";
const RUNNER: &str = "aura-queue-test";

/// A clean source tree of `o/r` on GitHub, with the build script in
/// `proj/scripts`; the tree and the script's path.
pub(super) fn source_tree() -> (tempfile::TempDir, PathBuf) {
    source_tree_building("exit 1\n")
}

/// [`source_tree`], its build script `script`.
fn source_tree_building(script_text: &str) -> (tempfile::TempDir, PathBuf) {
    let dir = tempfile::tempdir().unwrap_or_else(|e| panic!("{e}"));
    let scripts = dir.path().join("proj/scripts");
    std::fs::create_dir_all(&scripts).unwrap_or_else(|e| panic!("{e}"));
    let script = scripts.join("build-cloud-binary.sh");
    std::fs::write(&script, script_text).unwrap_or_else(|e| panic!("{e}"));
    git(dir.path(), &["init", "-q"]);
    git(
        dir.path(),
        &["remote", "add", "origin", "https://github.com/o/r.git"],
    );
    git(dir.path(), &["add", "-A"]);
    git(dir.path(), &["commit", "-qm", "first"]);
    (dir, script)
}

pub(super) fn head(dir: &Path) -> String {
    let out = crate::test_git::command()
        .arg("-C")
        .arg(dir)
        .args(["rev-parse", "HEAD"])
        .output()
        .unwrap_or_else(|e| panic!("{e}"));
    String::from_utf8_lossy(&out.stdout).trim().to_string()
}

/// This install's runner of `o/r`, in `status`.
pub(super) fn runner(fake: &FakeProvider, status: MachineStatus) {
    fake.insert_machine(MachineInfo {
        id: "vm-q".into(),
        name: RUNNER.into(),
        status,
        region: String::new(),
        vcpu: 8,
        memory_bytes: 0,
        disk_bytes: 0,
        domain: format!("{RUNNER}.boxd.sh"),
        public_ip: String::new(),
        ssh_port: 0,
        isolated: false,
        shared: false,
        labels: [
            (LABEL_ROLE.to_string(), ROLE_QUEUE_RUNNER.to_string()),
            (LABEL_REPO.to_string(), repo_tag(REPO)),
            (LABEL_INSTALL.to_string(), INSTALL.to_string()),
        ]
        .into(),
        source: None,
        created_ms: 0,
        boot_ms: 0,
        last_connected_ms: 0,
    });
}

/// The runner's cache folder, as a path on its machine.
fn cache() -> PathBuf {
    cache_dir(&runner_spec(RUNNER, REPO))
}

/// Publish `binary` as the build of `commit` in `dir` in a local cache,
/// and copy the cache's files onto the fake runner; the record.
pub(super) fn publish(fake: &FakeProvider, commit: &str, dir: &str, binary: &[u8]) -> BuildRecord {
    let local = tempfile::tempdir().unwrap_or_else(|e| panic!("{e}"));
    let file = local.path().join("aura");
    std::fs::write(&file, binary).unwrap_or_else(|e| panic!("{e}"));
    let store = CacheStore::open(&local.path().join("builds")).unwrap_or_else(|e| panic!("{e}"));
    let record = store
        .publish(Published {
            commit,
            dir,
            binary: &file,
            now_ms: 1,
        })
        .unwrap_or_else(|e| panic!("{e}"));
    for name in [
        INDEX_FILE.to_string(),
        KEY_FILE.to_string(),
        crate::build_cache::attest::ATTEST_KEY_FILE.to_string(),
        packed_file(&record.build),
    ] {
        let bytes = std::fs::read(store.dir().join(&name)).unwrap_or_else(|e| panic!("{e}"));
        let path = cache().join(&name).display().to_string();
        fake.put_file(RUNNER, &path, bytes);
    }
    record
}

fn adopter(fake: &Arc<FakeProvider>) -> Adopter {
    let provider: Arc<dyn VmProvider> = Arc::clone(fake) as Arc<dyn VmProvider>;
    Adopter::new(provider, INSTALL.into()).waiting(Duration::ZERO, Duration::ZERO)
}

#[tokio::test]
async fn a_clean_tree_at_a_published_commit_adopts_the_runners_build() {
    let (tree, script) = source_tree();
    let fake = Arc::new(FakeProvider::new());
    runner(&fake, MachineStatus::Running);
    let record = publish(&fake, &head(tree.path()), "proj", b"the runner's aura");
    let out = tree.path().join("home/bin/aura");
    let cached = adopter(&fake)
        .adopt(&script, &out)
        .await
        .unwrap_or_else(|why| panic!("{why}"));
    assert_eq!(
        std::fs::read(&out).ok().as_deref(),
        Some(&b"the runner's aura"[..])
    );
    assert_eq!(cached.build, record.build);
    assert_eq!(cached.runner, RUNNER);
    let sidecar: CachedBuild = serde_json::from_slice(
        &std::fs::read(sidecar_path(&out)).unwrap_or_else(|e| panic!("{e}")),
    )
    .unwrap_or_else(|e| panic!("{e}"));
    assert_eq!(sidecar, cached);
    assert_eq!(
        crate::snapshots::binary_digest(&out).ok(),
        Some(record.build),
        "the cloud build's id is the cached build's"
    );
}

/// What adopting gives in each case the hub builds here instead.
async fn misses(setup: impl FnOnce(&Path, &FakeProvider)) -> String {
    let (tree, script) = source_tree();
    let fake = Arc::new(FakeProvider::new());
    setup(tree.path(), &fake);
    let out = tree.path().join("home/bin/aura");
    let why = match adopter(&fake).adopt(&script, &out).await {
        Ok(cached) => panic!("adopted {cached:?}"),
        Err(why) => why,
    };
    assert!(!out.exists(), "nothing installed: {why}");
    assert!(!sidecar_path(&out).exists());
    why
}

#[tokio::test]
async fn a_dirty_tree_builds_here() {
    let why = misses(|tree, fake| {
        runner(fake, MachineStatus::Running);
        publish(fake, &head(tree), "proj", b"aura");
        std::fs::write(tree.join("proj/change.rs"), "x").unwrap_or_else(|e| panic!("{e}"));
    })
    .await;
    assert!(why.contains("uncommitted"), "{why}");
}

#[tokio::test]
async fn a_commit_the_runner_did_not_build_builds_here() {
    let why = misses(|_, fake| {
        runner(fake, MachineStatus::Running);
        publish(fake, "another-commit", "proj", b"aura");
    })
    .await;
    assert!(why.contains("no attested build of"), "{why}");
}

#[tokio::test]
async fn a_build_from_another_folder_builds_here() {
    let why = misses(|tree, fake| {
        runner(fake, MachineStatus::Running);
        publish(fake, &head(tree), "other", b"aura");
    })
    .await;
    assert!(why.contains("no attested build of"), "{why}");
}

#[tokio::test]
async fn a_runner_asleep_or_missing_builds_here() {
    let why = misses(|tree, fake| {
        runner(fake, MachineStatus::Hibernated);
        publish(fake, &head(tree), "proj", b"aura");
    })
    .await;
    assert!(why.contains("isn't awake"), "{why}");
    let why = misses(|_, _| {}).await;
    assert!(why.contains("no merge queue runner"), "{why}");
}

#[tokio::test]
async fn a_build_whose_bytes_are_not_its_id_builds_here() {
    let why = misses(|tree, fake| {
        runner(fake, MachineStatus::Running);
        let record = publish(fake, &head(tree), "proj", b"aura");
        let path = cache()
            .join(packed_file(&record.build))
            .display()
            .to_string();
        let swapped = pack(b"something else").unwrap_or_else(|e| panic!("{e}"));
        fake.put_file(RUNNER, &path, swapped);
    })
    .await;
    assert!(why.contains("digest"), "{why}");
}

/// Write `records` as the runner's index, each attested with its cache's
/// key when `attested`.
fn rewrite_index(fake: &FakeProvider, records: Vec<BuildRecord>, attested: bool) {
    let key_path = cache()
        .join(crate::build_cache::attest::ATTEST_KEY_FILE)
        .display()
        .to_string();
    let key_text = fake.file(RUNNER, &key_path).unwrap_or_default();
    let key = parse_key(&String::from_utf8_lossy(&key_text)).unwrap_or([0; 32]);
    let builds = records
        .into_iter()
        .map(|mut record| {
            record.attestation =
                attested.then(|| crate::build_cache::attest::attest(&key, &record));
            record
        })
        .collect();
    let index = CacheIndex {
        builds,
        ..CacheIndex::default()
    };
    let path = cache().join(INDEX_FILE).display().to_string();
    let bytes = serde_json::to_vec(&index).unwrap_or_else(|e| panic!("{e}"));
    fake.put_file(RUNNER, &path, bytes);
}

#[tokio::test]
async fn a_build_whose_sha256_is_not_the_indexs_builds_here() {
    let why = misses(|tree, fake| {
        runner(fake, MachineStatus::Running);
        let record = publish(fake, &head(tree), "proj", b"aura");
        let wrong = BuildRecord {
            sha256: "f".repeat(64),
            ..record
        };
        rewrite_index(fake, vec![wrong], true);
    })
    .await;
    assert!(why.contains("sha256"), "{why}");
}

#[tokio::test]
async fn an_index_entry_the_node_did_not_attest_is_never_adopted() {
    let why = misses(|tree, fake| {
        runner(fake, MachineStatus::Running);
        // A build that could write the index would add its own record,
        // with bytes that do match its id and sha256.
        let record = publish(fake, &head(tree), "proj", b"aura");
        rewrite_index(fake, vec![record], false);
    })
    .await;
    assert!(why.contains("no attested build of"), "{why}");
    let why = misses(|tree, fake| {
        runner(fake, MachineStatus::Running);
        let record = publish(fake, &head(tree), "proj", b"aura");
        let forged = BuildRecord {
            attestation: Some("0".repeat(64)),
            ..record
        };
        let index = CacheIndex {
            builds: vec![forged],
            ..CacheIndex::default()
        };
        let path = cache().join(INDEX_FILE).display().to_string();
        let bytes = serde_json::to_vec(&index).unwrap_or_else(|e| panic!("{e}"));
        fake.put_file(RUNNER, &path, bytes);
    })
    .await;
    assert!(why.contains("no attested build of"), "{why}");
}

#[tokio::test]
async fn a_commit_the_runner_builds_now_is_waited_for() {
    let (tree, script) = source_tree();
    let fake = Arc::new(FakeProvider::new());
    runner(&fake, MachineStatus::Running);
    let commit = head(tree.path());
    let building = CacheIndex {
        builds: Vec::new(),
        building: Some(commit.clone()),
        ..CacheIndex::default()
    };
    let index_path = cache().join(INDEX_FILE).display().to_string();
    let bytes = serde_json::to_vec(&building).unwrap_or_else(|e| panic!("{e}"));
    fake.put_file(RUNNER, &index_path, bytes);
    let later = Arc::clone(&fake);
    let publishing = tokio::spawn(async move {
        tokio::time::sleep(Duration::from_millis(100)).await;
        publish(&later, &commit, "proj", b"built meanwhile");
    });
    let provider: Arc<dyn VmProvider> = Arc::clone(&fake) as Arc<dyn VmProvider>;
    let waits = Adopter::new(provider, INSTALL.into())
        .waiting(Duration::from_secs(20), Duration::from_millis(20));
    let out = tree.path().join("home/bin/aura");
    let adopted = waits.adopt(&script, &out).await;
    publishing.await.unwrap_or_else(|e| panic!("{e}"));
    assert!(adopted.is_ok(), "{adopted:?}");
    assert_eq!(
        std::fs::read(&out).ok().as_deref(),
        Some(&b"built meanwhile"[..])
    );
}

/// Writes `local` as the build.
const BUILDS_HERE: &str = "printf local > \"$AURA_CLOUD_BINARY_OUT\"\n";

#[tokio::test]
async fn a_stale_cloud_build_adopts_the_runners_instead_of_building() {
    let (tree, script) = source_tree_building(BUILDS_HERE);
    let fake = Arc::new(FakeProvider::new());
    runner(&fake, MachineStatus::Running);
    publish(&fake, &head(tree.path()), "proj", b"the runner's aura");
    let out = tree.path().join("home/bin/aura");
    let build = super::super::cloud_build::CloudBuild::new(Some(script)).adopting(adopter(&fake));
    assert!(build.rebuild_if_stale(&out, std::time::SystemTime::UNIX_EPOCH));
    build.finished().await;
    assert_eq!(
        std::fs::read(&out).ok().as_deref(),
        Some(&b"the runner's aura"[..])
    );
    assert!(sidecar_path(&out).exists());
}

#[tokio::test]
async fn a_refused_build_is_built_here_and_drops_the_sidecar() {
    let (tree, script) = source_tree_building(BUILDS_HERE);
    let fake = Arc::new(FakeProvider::new());
    runner(&fake, MachineStatus::Running);
    publish(&fake, &head(tree.path()), "proj", b"the runner's aura");
    let out = tree.path().join("home/bin/aura");
    std::fs::create_dir_all(tree.path().join("home/bin")).unwrap_or_else(|e| panic!("{e}"));
    std::fs::write(sidecar_path(&out), b"{}").unwrap_or_else(|e| panic!("{e}"));
    let build = super::super::cloud_build::CloudBuild::new(Some(script)).adopting(adopter(&fake));
    assert!(build.rebuild(&out));
    build.finished().await;
    assert_eq!(std::fs::read(&out).ok().as_deref(), Some(&b"local"[..]));
    assert!(!sidecar_path(&out).exists());
}
