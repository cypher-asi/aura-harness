//! In `cloud`, the hub asks the build provider first: a build it holds is
//! adopted, one it lacks is requested (with the dirty tree's delta) and
//! waited for, a sleeping provider is woken, and a failed request falls
//! back to the runner's cache.

use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Duration;

use super::super::tests::{head, publish, runner, source_tree, INSTALL, REPO};
use super::super::Adopter;
use crate::build_cache::attest::ATTEST_KEY_FILE;
use crate::build_cache::key::BuildKey;
use crate::build_cache::provider::provider_spec;
use crate::build_cache::request::{
    delta_path, outcome_path, request_path, BuildRequest, RequestOutcome,
};
use crate::build_cache::store::{Provenance, Published};
use crate::build_cache::{cache_dir, packed_file, BuildOrigin, CacheStore, INDEX_FILE, KEY_FILE};
use crate::build_provider::ROLE_BUILD_PROVIDER;
use crate::fake::FakeProvider;
use crate::names::{repo_tag, LABEL_INSTALL, LABEL_ROLE};
use crate::provider::{MachineInfo, MachineStatus, VmProvider};
use crate::queue_runner::LABEL_REPO;
use crate::test_git::git;

const PROVIDER: &str = "aura-builds-inst01-test";

/// This install's provider of `o/r`, in `status`.
fn provider(fake: &FakeProvider, status: MachineStatus) {
    fake.insert_machine(MachineInfo {
        id: "vm-b".into(),
        name: PROVIDER.into(),
        status,
        region: String::new(),
        vcpu: 8,
        memory_bytes: 0,
        disk_bytes: 0,
        domain: format!("{PROVIDER}.boxd.sh"),
        public_ip: String::new(),
        ssh_port: 0,
        isolated: false,
        shared: false,
        labels: [
            (LABEL_ROLE.to_string(), ROLE_BUILD_PROVIDER.to_string()),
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

/// The provider's cache folder, as a path on its machine.
fn cache() -> PathBuf {
    cache_dir(&provider_spec(PROVIDER, REPO))
}

/// Keep `binary` as the provider's build of `key`, and copy its cache's
/// files onto the fake provider.
fn provide(fake: &FakeProvider, key: &BuildKey, binary: &[u8]) {
    let local = tempfile::tempdir().unwrap_or_else(|e| panic!("{e}"));
    let file = local.path().join("aura");
    std::fs::write(&file, binary).unwrap_or_else(|e| panic!("{e}"));
    let store = CacheStore::open(&local.path().join("builds")).unwrap_or_else(|e| panic!("{e}"));
    let record = store
        .publish_as(
            Published {
                commit: &key.commit,
                dir: &key.dir,
                binary: &file,
                now_ms: 1,
            },
            Provenance {
                origin: BuildOrigin::Requested,
                delta: key.delta.clone(),
                toolchain: None,
            },
        )
        .unwrap_or_else(|e| panic!("{e}"));
    for name in [
        INDEX_FILE.to_string(),
        KEY_FILE.to_string(),
        ATTEST_KEY_FILE.to_string(),
        packed_file(&record.build),
    ] {
        let bytes = std::fs::read(store.dir().join(&name)).unwrap_or_else(|e| panic!("{e}"));
        fake.put_file(PROVIDER, &cache().join(&name).display().to_string(), bytes);
    }
}

/// The tree's `HEAD` as origin's `main`, so origin holds it.
fn on_origin(tree: &Path) {
    git(tree, &["update-ref", "refs/remotes/origin/main", "HEAD"]);
}

fn adopter(fake: &Arc<FakeProvider>) -> Adopter {
    let provider: Arc<dyn VmProvider> = Arc::clone(fake) as Arc<dyn VmProvider>;
    Adopter::new(provider, INSTALL.into())
        .waiting(Duration::from_secs(5), Duration::from_millis(10))
        .requesting(true)
}

/// The file at `path` on the fake provider, as a path under its cache.
fn file(fake: &FakeProvider, path: &str) -> Option<Vec<u8>> {
    fake.file(PROVIDER, &cache().join(path).display().to_string())
}

#[tokio::test]
async fn a_build_the_provider_holds_is_adopted_with_its_source_named() {
    let (tree, script) = source_tree();
    on_origin(tree.path());
    let fake = Arc::new(FakeProvider::new());
    provider(&fake, MachineStatus::Running);
    provide(
        &fake,
        &BuildKey::commit(head(tree.path()), "proj"),
        b"the provider's aura",
    );
    let out = tree.path().join("home/bin/aura");
    let cached = adopter(&fake)
        .adopt(&script, &out)
        .await
        .unwrap_or_else(|w| panic!("{w}"));
    assert_eq!(
        std::fs::read(&out).ok().as_deref(),
        Some(&b"the provider's aura"[..])
    );
    assert_eq!(cached.runner, PROVIDER);
    assert_eq!(cached.source.as_deref(), Some("provider"));
}

/// The provider's side: build the first request that arrives on `fake`
/// (checking its delta came first) and record it built; the request.
fn answer_first_request(fake: &Arc<FakeProvider>) -> tokio::task::JoinHandle<BuildRequest> {
    let building = Arc::clone(fake);
    tokio::spawn(async move {
        loop {
            let requests: Vec<String> = building
                .calls_matching("Upload(")
                .into_iter()
                .filter(|call| call.contains("/requests/") && call.ends_with(".json)"))
                .collect();
            if let Some(call) = requests.first() {
                let path = call
                    .trim_start_matches(&format!("Upload({PROVIDER}, "))
                    .trim_end_matches(')');
                let bytes = building.file(PROVIDER, path).unwrap_or_default();
                let request: BuildRequest =
                    serde_json::from_slice(&bytes).unwrap_or_else(|e| panic!("{e}"));
                let id = request.key.id();
                assert!(
                    request.key.delta.is_none() || file(&building, &delta_path(&id)).is_some(),
                    "the delta came first"
                );
                provide(&building, &request.key, b"the dirty aura");
                let built = RequestOutcome::Built { build: "x".into() };
                let json = serde_json::to_vec(&built).unwrap_or_else(|e| panic!("{e}"));
                let outcome = cache().join(outcome_path(&id)).display().to_string();
                building.put_file(PROVIDER, &outcome, json);
                return request;
            }
            tokio::time::sleep(Duration::from_millis(5)).await;
        }
    })
}

#[tokio::test]
async fn a_dirty_tree_is_requested_with_its_delta_and_adopted_once_built() {
    let (tree, script) = source_tree();
    on_origin(tree.path());
    std::fs::write(tree.path().join("proj/change.rs"), "x").unwrap_or_else(|e| panic!("{e}"));
    let fake = Arc::new(FakeProvider::new());
    provider(&fake, MachineStatus::Running);
    let provider_side = answer_first_request(&fake);
    let out = tree.path().join("home/bin/aura");
    let cached = adopter(&fake)
        .adopt(&script, &out)
        .await
        .unwrap_or_else(|w| panic!("{w}"));
    let request = provider_side.await.unwrap_or_else(|e| panic!("{e}"));
    assert!(request.key.delta.is_some());
    assert!(!request.bundle, "origin holds HEAD");
    assert_eq!(request.key.commit, head(tree.path()));
    assert_eq!(cached.source.as_deref(), Some("provider (delta)"));
    assert_eq!(
        std::fs::read(&out).ok().as_deref(),
        Some(&b"the dirty aura"[..])
    );
    assert!(file(&fake, &request_path(&request.key.id())).is_some());
}

#[tokio::test]
async fn a_sleeping_provider_is_woken() {
    let (tree, script) = source_tree();
    on_origin(tree.path());
    let fake = Arc::new(FakeProvider::new());
    provider(&fake, MachineStatus::Hibernated);
    provide(&fake, &BuildKey::commit(head(tree.path()), "proj"), b"aura");
    let out = tree.path().join("home/bin/aura");
    adopter(&fake)
        .adopt(&script, &out)
        .await
        .unwrap_or_else(|w| panic!("{w}"));
    assert_eq!(fake.calls_matching("Wake(").len(), 1);
}

#[tokio::test]
async fn a_failed_request_falls_back_to_the_runners_cache() {
    let (tree, script) = source_tree();
    on_origin(tree.path());
    let fake = Arc::new(FakeProvider::new());
    provider(&fake, MachineStatus::Running);
    let key = BuildKey::commit(head(tree.path()), "proj");
    let failed = RequestOutcome::Failed {
        why: "cargo failed".into(),
    };
    let json = serde_json::to_vec(&failed).unwrap_or_else(|e| panic!("{e}"));
    fake.put_file(
        PROVIDER,
        &cache().join(outcome_path(&key.id())).display().to_string(),
        json,
    );
    runner(&fake, MachineStatus::Running);
    let record = publish(&fake, &head(tree.path()), "proj", b"the runner's aura");
    let out = tree.path().join("home/bin/aura");
    let cached = adopter(&fake)
        .adopt(&script, &out)
        .await
        .unwrap_or_else(|w| panic!("{w}"));
    assert_eq!(cached.build, record.build);
    assert_eq!(cached.source, None, "from the runner's cache");
}

#[tokio::test]
async fn without_requests_the_provider_is_never_asked() {
    let (tree, script) = source_tree();
    on_origin(tree.path());
    let fake = Arc::new(FakeProvider::new());
    provider(&fake, MachineStatus::Hibernated);
    let provider_api: Arc<dyn VmProvider> = Arc::clone(&fake) as Arc<dyn VmProvider>;
    let local = Adopter::new(provider_api, INSTALL.into()).waiting(Duration::ZERO, Duration::ZERO);
    let out = tree.path().join("home/bin/aura");
    assert!(local.adopt(&script, &out).await.is_err());
    assert!(fake.calls_matching("Wake(").is_empty());
}

#[tokio::test]
async fn a_record_the_provider_did_not_attest_is_asked_for_again() {
    let (tree, script) = source_tree();
    on_origin(tree.path());
    let fake = Arc::new(FakeProvider::new());
    provider(&fake, MachineStatus::Running);
    let key = BuildKey::commit(head(tree.path()), "proj");
    provide(&fake, &key, b"a build that wrote its own record");
    let index_path = cache().join(INDEX_FILE).display().to_string();
    let bytes = fake.file(PROVIDER, &index_path).unwrap_or_default();
    let mut index = crate::build_cache::CacheIndex::parse(&bytes);
    for record in &mut index.builds {
        record.attestation = None;
    }
    let json = serde_json::to_vec(&index).unwrap_or_else(|e| panic!("{e}"));
    fake.put_file(PROVIDER, &index_path, json);
    let provider_side = answer_first_request(&fake);
    let out = tree.path().join("home/bin/aura");
    adopter(&fake)
        .adopt(&script, &out)
        .await
        .unwrap_or_else(|w| panic!("{w}"));
    let request = provider_side.await.unwrap_or_else(|e| panic!("{e}"));
    assert_eq!(request.key, key);
    assert_eq!(
        std::fs::read(&out).ok().as_deref(),
        Some(&b"the dirty aura"[..]),
        "only the attested build is adopted"
    );
}
