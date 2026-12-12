//! A start uses the project's last snapshot whenever it can host the
//! member, whatever changed, and the next one builds in the background:
//! on the last one while the toolchain holds, on the base otherwise.

use std::path::Path;
use std::sync::Arc;

use super::tests::{builder, git, project};
use super::{AuraBinary, SnapshotBuilder, SnapshotRecord, SnapshotSettings};
use crate::fake::FakeProvider;
use crate::fleet::MemoryLedger;
use aura_config::MachineSize;

/// The builder of `fake`'s last project build.
fn last_create(fake: &FakeProvider) -> String {
    fake.calls_matching("Create(")
        .last()
        .cloned()
        .unwrap_or_default()
}

/// A repo of two Cargo workspaces under `repos/`, nothing at its top.
fn repo_of_projects() -> tempfile::TempDir {
    let dir = tempfile::tempdir().expect("tempdir");
    let top = dir.path();
    git(top, &["init", "-q"]);
    git(top, &["config", "user.email", "t@t"]);
    git(top, &["config", "user.name", "t"]);
    git(top, &["config", "commit.gpgsign", "false"]);
    for folder in ["repos/a", "repos/b"] {
        std::fs::create_dir_all(top.join(folder)).expect("mkdir");
        std::fs::write(top.join(folder).join("Cargo.toml"), "[workspace]\n").expect("write");
        std::fs::write(top.join(folder).join("Cargo.lock"), "v1").expect("write");
    }
    git(top, &["add", "-A"]);
    git(top, &["commit", "-q", "-m", "init"]);
    dir
}

/// Build `p1` in `dir` with `command`, change the project with `change`,
/// start again: the start's record and the next one, built.
async fn start_after(
    dir: &Path,
    command: (Option<&str>, Option<&str>),
    change: impl FnOnce(&Path),
) -> (FakeProvider, SnapshotRecord, SnapshotRecord, SnapshotRecord) {
    let home = tempfile::tempdir().expect("home");
    let fake = FakeProvider::new();
    let (builder, _) = builder(&fake, home.path());
    let first = builder
        .ensure_project("p1", dir, command.0, false)
        .await
        .expect("build");
    change(dir);
    let started = builder
        .ensure_project("p1", dir, command.1, false)
        .await
        .expect("start");
    builder.rebuilt("p1").await;
    let next = builder
        .ensure_project("p1", dir, command.1, false)
        .await
        .expect("cached");
    (fake, first, started, next)
}

#[tokio::test]
async fn a_build_command_change_starts_from_the_last_snapshot_and_builds_on_it() {
    let dir = project();
    let (fake, first, started, next) =
        start_after(dir.path(), (Some("make a"), Some("make b")), |_| {}).await;
    assert_eq!(started, first, "the start doesn't wait");
    assert!(
        last_create(&fake).contains("Snapshot(\"aura-proj-p1\")"),
        "{:?}",
        fake.calls_matching("Create(")
    );
    assert_eq!((next.version, next.warm), (2, 1));
    assert!(fake.calls().iter().any(|c| c.contains("make b")));
}

#[tokio::test]
async fn a_project_removed_under_repos_starts_from_the_last_snapshot() {
    let dir = repo_of_projects();
    let (fake, first, started, next) = start_after(dir.path(), (None, None), |top| {
        git(top, &["rm", "-rq", "repos/b"]);
        git(top, &["commit", "-qm", "drop b"]);
    })
    .await;
    assert_eq!(started, first);
    assert!(last_create(&fake).contains("Snapshot(\"aura-proj-p1\")"));
    assert_eq!(next.warm, 1);
    assert_ne!(next.fingerprint, first.fingerprint);
}

#[tokio::test]
async fn a_toolchain_change_starts_from_the_last_snapshot_and_builds_on_the_base() {
    let dir = project();
    let (fake, first, started, next) = start_after(dir.path(), (None, None), |top| {
        let toolchain = "[toolchain]\nchannel = \"1.90\"\n";
        std::fs::write(top.join("rust-toolchain.toml"), toolchain).expect("write");
        git(top, &["add", "-A"]);
        git(top, &["commit", "-qm", "toolchain"]);
    })
    .await;
    assert_eq!(started, first, "the start doesn't wait");
    assert!(
        last_create(&fake).contains("Snapshot(\"aura-base\")"),
        "{:?}",
        fake.calls_matching("Create(")
    );
    assert_eq!((next.version, next.warm), (2, 0));
}

/// A builder of `fake` in `home` whose aura is `version`.
fn builder_at(fake: &FakeProvider, home: &Path, version: &str) -> Arc<SnapshotBuilder> {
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
async fn a_new_base_does_not_start_from_the_last_snapshot() {
    let dir = project();
    let home = tempfile::tempdir().expect("home");
    let fake = FakeProvider::new();
    let first = builder_at(&fake, home.path(), "0.1.0")
        .ensure_project("p1", dir.path(), None, false)
        .await
        .expect("build");
    let newer = builder_at(&fake, home.path(), "0.2.0");
    let started = newer
        .ensure_project("p1", dir.path(), None, false)
        .await
        .expect("rebuilt");
    assert_ne!(started, first, "it waits for a snapshot on the new base");
    assert_eq!(started.version, 2);
    assert_eq!(fake.calls_matching("SaveSnapshot(").len(), 4);
}
