//! A build provider fetches its mirror, builds requests (a commit on any
//! branch, a commit with a source delta, a commit only a bundle holds)
//! before tips, and records each outcome.

use std::path::Path;

use super::super::tests::{jail, runner_repo, BUILDS};
use crate::build_cache::key::BuildKey;
use crate::build_cache::publish::{Publisher, Tick};
use crate::build_cache::request::{
    bundle_path, delta_path, request_path, BuildRequest, RequestOutcome,
};
use crate::build_cache::{BuildOrigin, CacheStore};
use crate::test_git::git;

/// `git rev-parse rev` in `dir`.
fn rev(dir: &Path, rev: &str) -> String {
    let out = crate::test_git::command()
        .arg("-C")
        .arg(dir)
        .args(["rev-parse", rev])
        .output()
        .unwrap_or_else(|e| panic!("{e}"));
    String::from_utf8_lossy(&out.stdout).trim().to_string()
}

/// Commit `script` as the build script on branch `branch` of the repo at
/// `dir`; the commit.
fn commit_script(dir: &Path, branch: &str, script: &str) -> String {
    git(dir, &["checkout", "-q", "-B", branch]);
    let script = format!("# {branch}\n{script}");
    std::fs::write(dir.join("proj/scripts/build-cloud-binary.sh"), script)
        .unwrap_or_else(|e| panic!("{e}"));
    git(dir, &["commit", "-qam", branch]);
    rev(dir, "HEAD")
}

/// Ask `store` for `key` as a hub does: the delta and bundle first, the
/// request last.
fn ask(store: &CacheStore, key: &BuildKey, delta: Option<&[u8]>, bundle: Option<&[u8]>) -> String {
    let id = key.id();
    if let Some(delta) = delta {
        std::fs::write(store.dir().join(delta_path(&id)), delta).unwrap_or_else(|e| panic!("{e}"));
    }
    if let Some(bundle) = bundle {
        std::fs::write(store.dir().join(bundle_path(&id)), bundle)
            .unwrap_or_else(|e| panic!("{e}"));
    }
    let request = BuildRequest {
        key: key.clone(),
        bundle: bundle.is_some(),
        requested_ms: 1,
    };
    let json = serde_json::to_vec(&request).unwrap_or_else(|e| panic!("{e}"));
    std::fs::write(store.dir().join(request_path(&id)), json).unwrap_or_else(|e| panic!("{e}"));
    id
}

#[tokio::test]
async fn a_provider_fetches_a_new_branch_and_builds_a_requested_commit_before_the_tip() {
    let top = tempfile::tempdir().unwrap_or_else(|e| panic!("{e}"));
    let spec = runner_repo(top.path(), true, BUILDS);
    let origin = top.path().join("origin");
    let main = rev(&origin, "main");
    let feature = commit_script(&origin, "feature", BUILDS);
    let publisher = Publisher::provider(spec, jail(top.path())).unwrap_or_else(|e| panic!("{e}"));
    assert!(publisher.is_provider());
    let store = publisher.store();
    let id = ask(&store, &BuildKey::commit(&feature, "proj"), None, None);
    let Tick::Published(record) = publisher.tick().await else {
        panic!("the request wasn't built first");
    };
    assert_eq!(record.commit, feature);
    assert_eq!(record.origin, BuildOrigin::Requested);
    assert_eq!(
        store.request_outcome(&id),
        Some(RequestOutcome::Built {
            build: record.build.clone()
        })
    );
    let Tick::Published(tip) = publisher.tick().await else {
        panic!("the tip wasn't built next");
    };
    assert_eq!(tip.commit, main);
    assert_eq!(tip.origin, BuildOrigin::Published);
}

#[tokio::test]
async fn a_dirty_tree_is_built_from_its_commit_and_delta() {
    let top = tempfile::tempdir().unwrap_or_else(|e| panic!("{e}"));
    let spec = runner_repo(top.path(), true, BUILDS);
    let origin = top.path().join("origin");
    let main = rev(&origin, "main");
    // The hub's tree: the build script changed, not committed.
    let hub = top.path().join("hub");
    git(
        top.path(),
        &["clone", "-q", &origin.display().to_string(), "hub"],
    );
    std::fs::write(
        hub.join("proj/scripts/build-cloud-binary.sh"),
        "printf 'dirty aura' > \"$AURA_CLOUD_BINARY_OUT\"\n",
    )
    .unwrap_or_else(|e| panic!("{e}"));
    let changes = crate::delta::collect(&hub, &main).unwrap_or_else(|e| panic!("{e}"));
    let packed = crate::delta::pack(&hub, &changes).unwrap_or_else(|e| panic!("{e}"));
    let key = BuildKey::with_delta(&main, &packed, "proj");
    let publisher = Publisher::provider(spec, jail(top.path())).unwrap_or_else(|e| panic!("{e}"));
    let store = publisher.store();
    ask(&store, &key, Some(&packed), None);
    let Tick::Published(record) = publisher.tick().await else {
        panic!("not built");
    };
    assert_eq!(record.build, crate::fleet::build_digest(b"dirty aura"));
    assert_eq!(record.delta, key.delta);
    let index = store.index();
    assert!(index.by_key(&main, key.delta.as_deref(), "proj").is_some());
    assert!(
        index.by_commit(&main, "proj").is_none(),
        "never taken for the commit alone"
    );
}

#[tokio::test]
async fn a_commit_origin_lacks_is_built_from_its_bundle() {
    let top = tempfile::tempdir().unwrap_or_else(|e| panic!("{e}"));
    let spec = runner_repo(top.path(), true, BUILDS);
    let origin = top.path().join("origin");
    let main = rev(&origin, "main");
    let hub = top.path().join("hub");
    git(
        top.path(),
        &["clone", "-q", &origin.display().to_string(), "hub"],
    );
    let local = commit_script(&hub, "local", BUILDS);
    let bundle = top.path().join("local.bundle");
    git(
        &hub,
        &[
            "bundle",
            "create",
            &bundle.display().to_string(),
            &format!("{main}..HEAD"),
        ],
    );
    let bytes = std::fs::read(&bundle).unwrap_or_else(|e| panic!("{e}"));
    let publisher = Publisher::provider(spec, jail(top.path())).unwrap_or_else(|e| panic!("{e}"));
    let store = publisher.store();
    let id = ask(
        &store,
        &BuildKey::commit(&local, "proj"),
        None,
        Some(&bytes),
    );
    let Tick::Published(record) = publisher.tick().await else {
        panic!("not built");
    };
    assert_eq!(record.commit, local);
    assert!(
        !store.dir().join(bundle_path(&id)).exists(),
        "the bundle is dropped"
    );
}

#[tokio::test]
async fn a_failed_request_is_recorded_and_not_built_again() {
    let top = tempfile::tempdir().unwrap_or_else(|e| panic!("{e}"));
    let spec = runner_repo(top.path(), true, BUILDS);
    let publisher = Publisher::provider(spec, jail(top.path())).unwrap_or_else(|e| panic!("{e}"));
    let store = publisher.store();
    let missing = "0123456789abcdef0123456789abcdef01234567";
    let id = ask(&store, &BuildKey::commit(missing, "proj"), None, None);
    assert!(matches!(publisher.tick().await, Tick::Failed(_)));
    assert!(matches!(
        store.request_outcome(&id),
        Some(RequestOutcome::Failed { .. })
    ));
    assert!(store.pending_requests().is_empty());
}

#[tokio::test]
async fn a_runners_publisher_ignores_requests() {
    let top = tempfile::tempdir().unwrap_or_else(|e| panic!("{e}"));
    let spec = runner_repo(top.path(), true, BUILDS);
    let origin = top.path().join("origin");
    let main = rev(&origin, "main");
    let publisher = Publisher::open(spec, jail(top.path())).unwrap_or_else(|e| panic!("{e}"));
    let store = publisher.store();
    let missing = "0123456789abcdef0123456789abcdef01234567";
    ask(&store, &BuildKey::commit(missing, "proj"), None, None);
    let Tick::Published(tip) = publisher.tick().await else {
        panic!("the tip wasn't built");
    };
    assert_eq!(tip.commit, main);
    assert_eq!(store.pending_requests().len(), 1);
}

#[tokio::test]
async fn a_runner_builds_no_tips_while_a_provider_is_up() {
    let top = tempfile::tempdir().unwrap_or_else(|e| panic!("{e}"));
    let spec = runner_repo(top.path(), true, BUILDS);
    let publisher = Publisher::open(spec, jail(top.path())).unwrap_or_else(|e| panic!("{e}"));
    let store = publisher.store();
    let marker = store.dir().join(crate::build_cache::provider::PROVIDER_UP);
    std::fs::write(&marker, b"").unwrap_or_else(|e| panic!("{e}"));
    assert_eq!(publisher.tick().await, Tick::Idle);
    std::fs::remove_file(&marker).unwrap_or_else(|e| panic!("{e}"));
    assert!(matches!(publisher.tick().await, Tick::Published(_)));
}
