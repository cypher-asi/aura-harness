//! Which snapshot a start takes: reused while its key holds and boxd has
//! a ready version of it, rebuilt otherwise, with the reason shown.

use std::path::Path;

use super::fingerprint::project_key_at;
use super::tests::{builder, git, project};
use super::why::{key_changed, BASE_REBUILT_BECAUSE, REBUILT_BECAUSE};
use super::{
    default_build_command_at, project_fingerprint_at, AuraBinary, SnapshotBuilder, SnapshotIndex,
    SnapshotSettings,
};
use crate::boot::{BootEvent, BootReporter};
use crate::fake::FakeProvider;
use crate::fleet::MemoryLedger;
use aura_config::MachineSize;
use std::sync::Arc;

/// The values of boot facts `key` that `rx` has received so far.
fn facts(rx: &mut tokio::sync::mpsc::UnboundedReceiver<BootEvent>, key: &str) -> Vec<String> {
    std::iter::from_fn(|| rx.try_recv().ok())
        .filter_map(|event| match event {
            BootEvent::Fact { key: k, value } if k == key => Some(value),
            _ => None,
        })
        .collect()
}

/// Write `text` to `path` under `dir`, its folders made.
fn write(dir: &Path, path: &str, text: &str) {
    let file = dir.join(path);
    std::fs::create_dir_all(file.parent().expect("parent")).expect("mkdir");
    std::fs::write(file, text).expect("write");
}

/// A repo of projects: `repos/a`, a Cargo workspace, and nothing at its
/// top to build.
fn repo_of_projects() -> tempfile::TempDir {
    let dir = tempfile::tempdir().expect("tempdir");
    git(dir.path(), &["init", "-q"]);
    git(dir.path(), &["config", "user.email", "t@t"]);
    git(dir.path(), &["config", "user.name", "t"]);
    write(dir.path(), "repos/a/Cargo.toml", "[workspace]\n");
    write(dir.path(), "repos/a/Cargo.lock", "v1");
    git(dir.path(), &["add", "-A"]);
    git(dir.path(), &["commit", "-q", "-m", "init"]);
    dir
}

/// `dir`'s HEAD.
fn head(dir: &Path) -> String {
    crate::delta::head_commit(dir).expect("head")
}

/// A builder on `fake` keeping its index in `home`, for aura `version`.
fn builder_for(fake: &FakeProvider, home: &Path, version: &str) -> Arc<SnapshotBuilder> {
    Arc::new(SnapshotBuilder::new(
        Arc::new(fake.clone()),
        Arc::new(MemoryLedger::default()),
        SnapshotSettings {
            install: "inst-1".to_string(),
            size: MachineSize::S4x16,
            isolated: true,
            aura_version: version.to_string(),
            binary: AuraBinary::Installed,
            request_builds: false,
            light_first: false,
        },
        home.join("cloud"),
    ))
}

#[tokio::test]
async fn a_snapshot_whose_next_version_is_being_saved_is_still_reused() {
    let dir = project();
    let home = tempfile::tempdir().expect("home");
    let fake = FakeProvider::new();
    let (builder, _) = builder(&fake, home.path());
    let first = builder
        .ensure_project("p1", dir.path(), None, false)
        .await
        .expect("build");
    fake.set_snapshot_state("aura-base", "pending", 1);
    fake.set_snapshot_state("aura-proj-p1", "pending", 1);
    let creates = fake.calls_matching("Create(").len();

    let (boot, mut rx) = BootReporter::channel();
    let again = builder
        .ensure_project_reported("p1", dir.path(), None, false, &boot)
        .await
        .expect("reuse");

    assert_eq!(again, first);
    assert_eq!(fake.calls_matching("Create(").len(), creates, "no builder");
    assert_eq!(fake.calls_matching("SaveSnapshot(").len(), 2);
    assert!(facts(&mut rx, REBUILT_BECAUSE).is_empty());
}

#[tokio::test]
async fn a_snapshot_boxd_has_no_ready_version_of_is_rebuilt_and_says_why() {
    let dir = project();
    let home = tempfile::tempdir().expect("home");
    let fake = FakeProvider::new();
    let (builder, _) = builder(&fake, home.path());
    builder
        .ensure_project("p1", dir.path(), None, false)
        .await
        .expect("build");
    fake.set_snapshot_state("aura-proj-p1", "failed", 0);

    let (boot, mut rx) = BootReporter::channel();
    builder
        .ensure_project_reported("p1", dir.path(), None, false, &boot)
        .await
        .expect("rebuild");

    assert_eq!(fake.calls_matching("SaveSnapshot(").len(), 3);
    let said = facts(&mut rx, REBUILT_BECAUSE);
    assert_eq!(
        said,
        vec!["aura-proj-p1 has no ready version on boxd (it is failed)".to_string()]
    );
}

#[tokio::test]
async fn a_folder_only_the_working_tree_has_changes_neither_key_nor_choice() {
    let dir = repo_of_projects();
    let commit = head(dir.path());
    let home = tempfile::tempdir().expect("home");
    let fake = FakeProvider::new();
    let (builder, _) = builder(&fake, home.path());
    let first = builder
        .ensure_project("p1", dir.path(), None, false)
        .await
        .expect("build");
    let key = project_fingerprint_at(dir.path(), &commit, "b", "c");
    let command = default_build_command_at(dir.path(), &commit);

    write(dir.path(), "repos/scratch/Cargo.toml", "[workspace]\n");
    write(dir.path(), "repos/scratch/Cargo.lock", "local");

    assert_eq!(project_fingerprint_at(dir.path(), &commit, "b", "c"), key);
    assert_eq!(default_build_command_at(dir.path(), &commit), command);
    assert_eq!(
        command,
        "(cd repos/a && cargo fetch && cargo test --workspace --no-run)"
    );
    let again = builder
        .ensure_project("p1", dir.path(), None, false)
        .await
        .expect("reuse");
    assert_eq!(again, first);
    assert_eq!(
        fake.calls_matching("SaveSnapshot(").len(),
        2,
        "nothing built"
    );
}

#[test]
fn a_changed_key_names_what_changed() {
    let dir = repo_of_projects();
    let before = project_key_at(dir.path(), &head(dir.path()), "b", "c");
    let record = super::SnapshotRecord {
        name: "aura-proj-p1".into(),
        fingerprint: before.fingerprint.clone(),
        commit: None,
        version: 1,
        built_ms: 0,
        aura_build: None,
        warm: 0,
        crates: None,
        parts: Some(before.parts.clone()),
        light: false,
    };
    write(dir.path(), "repos/a/Cargo.lock", "v2");
    write(dir.path(), "repos/b/Cargo.toml", "[workspace]\n");
    git(dir.path(), &["add", "-A"]);
    git(dir.path(), &["commit", "-qm", "v2"]);
    let after = project_key_at(dir.path(), &head(dir.path()), "b2", "c");

    assert_eq!(key_changed(Some(&record), &before), None);
    assert_eq!(
        key_changed(Some(&record), &after).as_deref(),
        Some(
            "the base image changed; repos/a/Cargo.lock changed; \
             the projects under repos/ changed (repos/a → repos/a, repos/b)"
        )
    );
    let old = super::SnapshotRecord {
        parts: None,
        ..record
    };
    assert!(key_changed(Some(&old), &after)
        .is_some_and(|why| why.contains("the old snapshot recorded no details")));
}

#[tokio::test]
async fn a_base_rebuild_and_a_toolchain_change_say_what_changed() {
    let dir = project();
    let home = tempfile::tempdir().expect("home");
    let fake = FakeProvider::new();
    builder_for(&fake, home.path(), "0.1.0")
        .ensure_project("p1", dir.path(), None, false)
        .await
        .expect("build");
    write(dir.path(), "rust-toolchain.toml", "[toolchain]\n");
    git(dir.path(), &["add", "-A"]);
    git(dir.path(), &["commit", "-qm", "toolchain"]);

    let (boot, mut rx) = BootReporter::channel();
    builder_for(&fake, home.path(), "0.2.0")
        .ensure_project_reported("p1", dir.path(), None, false, &boot)
        .await
        .expect("rebuild");

    let events: Vec<BootEvent> = std::iter::from_fn(|| rx.try_recv().ok()).collect();
    let fact = |wanted: &str| -> Vec<String> {
        events
            .iter()
            .filter_map(|event| match event {
                BootEvent::Fact { key, value } if key == wanted => Some(value.clone()),
                _ => None,
            })
            .collect()
    };
    let protocol = aura_core_protocol::cloud::NODE_PROTOCOL;
    assert_eq!(
        fact(BASE_REBUILT_BECAUSE),
        vec![format!(
            "aura changed (0.1.0+protocol{protocol} → 0.2.0+protocol{protocol})"
        )]
    );
    assert_eq!(
        fact(REBUILT_BECAUSE),
        vec!["the base image changed; rust-toolchain.toml was added".to_string()]
    );
}

#[tokio::test]
async fn a_record_saved_before_parts_were_kept_is_still_reused() {
    let dir = project();
    let home = tempfile::tempdir().expect("home");
    let fake = FakeProvider::new();
    let (builder, _) = builder(&fake, home.path());
    let first = builder
        .ensure_project("p1", dir.path(), None, false)
        .await
        .expect("build");
    let path = home.path().join("cloud/snapshots.json");
    let mut json: serde_json::Value =
        serde_json::from_slice(&std::fs::read(&path).expect("read")).expect("json");
    for record in json["records"]
        .as_object_mut()
        .expect("records")
        .values_mut()
    {
        record.as_object_mut().expect("record").remove("parts");
    }
    std::fs::write(&path, serde_json::to_vec(&json).expect("encode")).expect("write");

    let (restarted, _) = super::tests::builder(&fake, home.path());
    let again = restarted
        .ensure_project("p1", dir.path(), None, false)
        .await
        .expect("reuse");

    assert_eq!(again.parts, None);
    assert_eq!((again.name, again.version), (first.name, first.version));
    assert_eq!(
        fake.calls_matching("SaveSnapshot(").len(),
        2,
        "nothing built"
    );
}

#[tokio::test]
async fn storing_before_the_index_was_read_keeps_the_other_records() {
    let dir = project();
    let home = tempfile::tempdir().expect("home");
    let fake = FakeProvider::new();
    let (builder, _) = builder(&fake, home.path());
    let first = builder
        .ensure_project("p1", dir.path(), None, false)
        .await
        .expect("build");

    let (restarted, _) = super::tests::builder(&fake, home.path());
    restarted.store("p2", first.clone()).await.expect("store");
    restarted.forget("p2").await.expect("forget");
    restarted.store("p3", first).await.expect("store");

    let index = SnapshotIndex::load(&home.path().join("cloud/snapshots.json")).await;
    let keys: Vec<&str> = index.records.keys().map(String::as_str).collect();
    assert_eq!(keys, vec!["aura-base", "p1", "p3"]);
}

#[test]
fn a_commit_only_origin_has_is_fetched() {
    let origin = tempfile::tempdir().expect("origin");
    git(origin.path(), &["init", "-q", "--bare"]);
    // The clone below checks out origin's HEAD: point it at the branch
    // pushed, whatever this machine's `init.defaultBranch` is.
    git(origin.path(), &["symbolic-ref", "HEAD", "refs/heads/main"]);
    let hub = project();
    let url = origin.path().to_string_lossy().to_string();
    git(hub.path(), &["remote", "add", "origin", &url]);
    git(
        hub.path(),
        &["push", "-q", "origin", "HEAD:refs/heads/main"],
    );
    let other = tempfile::tempdir().expect("other");
    git(other.path(), &["clone", "-q", &url, "."]);
    git(other.path(), &["config", "user.email", "t@t"]);
    git(other.path(), &["config", "user.name", "t"]);
    write(other.path(), "Cargo.lock", "v2");
    git(other.path(), &["commit", "-qam", "v2"]);
    git(
        other.path(),
        &["push", "-q", "origin", "HEAD:refs/heads/main"],
    );
    let commit = head(other.path());

    assert!(!crate::delta::has_commit(hub.path(), &commit));
    assert!(crate::delta::fetch_commit(hub.path(), &commit));
    assert!(crate::delta::has_commit(hub.path(), &commit));
    assert!(!crate::delta::fetch_commit(
        hub.path(),
        "0123456789abcdef0123456789abcdef01234567"
    ));
}
