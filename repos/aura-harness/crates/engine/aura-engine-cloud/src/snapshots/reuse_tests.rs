//! A project whose lockfiles alone changed starts from its last snapshot
//! while the next one builds in the background, on the last one.

use std::path::Path;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::Arc;

use super::project::MAX_WARM_BUILDS;
use super::tests::{builder, git, project};
use super::SnapshotRecord;
use crate::boot::{BootEvent, BootReporter};
use crate::fake::FakeProvider;
use crate::ExecOutput;
use aura_core_types::VmEvent;

/// Commit `text` as `dir`'s `Cargo.lock`.
fn change_lockfile(dir: &Path, text: &str) {
    std::fs::write(dir.join("Cargo.lock"), text).expect("write");
    git(dir, &["commit", "-qam", text]);
}

/// The `snapshot` facts `rx` has received so far.
fn snapshot_facts(rx: &mut tokio::sync::mpsc::UnboundedReceiver<BootEvent>) -> Vec<String> {
    std::iter::from_fn(|| rx.try_recv().ok())
        .filter_map(|event| match event {
            BootEvent::Fact { key, value } if key == "snapshot" => Some(value),
            _ => None,
        })
        .collect()
}

/// A fake whose project builds after the first `ok` fail as the code's
/// fault, and whose commands containing `refused` fail; returns it and
/// the count of builds.
fn failing_after(ok: usize, refused: Option<&'static str>) -> (FakeProvider, Arc<AtomicUsize>) {
    let fake = FakeProvider::new();
    let builds = Arc::new(AtomicUsize::new(0));
    let counted = Arc::clone(&builds);
    fake.on_exec(Arc::new(move |_, command, _| {
        let failed = refused.is_some_and(|refused| command.contains(refused))
            || (command.contains("cargo fetch") && counted.fetch_add(1, Ordering::SeqCst) >= ok);
        ExecOutput {
            exit_code: i32::from(failed),
            stdout: Vec::new(),
            stderr: if failed {
                b"error[E0425]: cannot find value `x` in this scope".to_vec()
            } else {
                Vec::new()
            },
        }
    }));
    (fake, builds)
}

#[tokio::test]
async fn a_lockfile_change_starts_from_the_last_snapshot_and_builds_the_next_on_it() {
    let dir = project();
    let home = tempfile::tempdir().expect("home");
    let fake = FakeProvider::new();
    let (builder, ledger) = builder(&fake, home.path());
    let first = builder
        .ensure_project("p1", dir.path(), None, false)
        .await
        .expect("build");

    change_lockfile(dir.path(), "v2");
    let (boot, mut rx) = BootReporter::channel();
    let started = builder
        .ensure_project_reported("p1", dir.path(), None, false, &boot)
        .await
        .expect("start");
    assert_eq!(started, first, "the start doesn't wait for the next");
    let facts = snapshot_facts(&mut rx);
    assert!(
        facts.iter().any(
            |f| f.starts_with("aura-proj-p1 v1, the lockfiles changed since")
                && f.ends_with("while a new one builds in the background")
        ),
        "{facts:?}"
    );

    builder.rebuilt("p1").await;
    let creates = fake.calls_matching("Create(");
    assert_eq!(creates.len(), 3, "{creates:?}");
    assert!(
        creates[2].contains("Snapshot(\"aura-proj-p1\")"),
        "{}",
        creates[2]
    );
    let calls = fake.calls();
    assert!(calls.iter().any(|c| c.contains("git bundle unbundle")));
    let clones = calls.iter().filter(|c| c.contains("git clone")).count();
    assert_eq!(clones, 1, "only the first build clones");

    let next = builder
        .ensure_project("p1", dir.path(), None, false)
        .await
        .expect("the next, cached");
    assert_eq!((next.version, next.warm), (2, 1));
    assert_ne!(next.commit, first.commit);
    assert_eq!(fake.calls_matching("SaveSnapshot(").len(), 3);
    assert_eq!(
        ledger.events("0://cloud/project/p1"),
        vec![VmEvent::SnapshotSaved; 2]
    );
}

#[tokio::test]
async fn starts_during_a_background_build_share_it() {
    let dir = project();
    let home = tempfile::tempdir().expect("home");
    let fake = FakeProvider::new();
    let (builder, _) = builder(&fake, home.path());
    let first = builder
        .ensure_project("p1", dir.path(), None, false)
        .await
        .expect("build");

    change_lockfile(dir.path(), "v2");
    let start = || builder.ensure_project("p1", dir.path(), None, false);
    let (a, b) = tokio::join!(start(), start());
    assert_eq!((a.expect("a"), b.expect("b")), (first.clone(), first));
    builder.rebuilt("p1").await;
    assert_eq!(
        fake.calls_matching("SaveSnapshot(").len(),
        3,
        "the base, p1 and one next p1"
    );
}

#[tokio::test]
async fn a_build_on_the_last_snapshot_that_fails_is_made_on_the_base() {
    let dir = project();
    let home = tempfile::tempdir().expect("home");
    let (fake, _) = failing_after(usize::MAX, Some("git bundle unbundle"));
    let (builder, ledger) = builder(&fake, home.path());
    builder
        .ensure_project("p1", dir.path(), None, false)
        .await
        .expect("build");

    change_lockfile(dir.path(), "v2");
    builder
        .ensure_project("p1", dir.path(), None, false)
        .await
        .expect("start");
    builder.rebuilt("p1").await;
    let creates = fake.calls_matching("Create(");
    assert_eq!(creates.len(), 4, "{creates:?}");
    assert!(
        creates[2].contains("Snapshot(\"aura-proj-p1\")"),
        "{}",
        creates[2]
    );
    assert!(
        creates[3].contains("Snapshot(\"aura-base\")"),
        "{}",
        creates[3]
    );
    let next = builder
        .ensure_project("p1", dir.path(), None, false)
        .await
        .expect("cached");
    assert_eq!((next.version, next.warm), (2, 0));
    assert_eq!(
        ledger.events("0://cloud/project/p1"),
        vec![
            VmEvent::SnapshotSaved,
            VmEvent::Error,
            VmEvent::SnapshotSaved
        ]
    );
}

#[tokio::test]
async fn after_ten_builds_on_the_last_snapshot_the_next_is_made_on_the_base() {
    let dir = project();
    let home = tempfile::tempdir().expect("home");
    let fake = FakeProvider::new();
    let (builder, _) = builder(&fake, home.path());
    let first = builder
        .ensure_project("p1", dir.path(), None, false)
        .await
        .expect("build");
    let tenth = SnapshotRecord {
        warm: MAX_WARM_BUILDS,
        ..first
    };
    builder.store("p1", tenth.clone()).await.expect("store");

    change_lockfile(dir.path(), "v2");
    let started = builder
        .ensure_project("p1", dir.path(), None, false)
        .await
        .expect("start");
    assert_eq!(started, tenth, "it still stands in");
    builder.rebuilt("p1").await;
    let creates = fake.calls_matching("Create(");
    assert!(
        creates[2].contains("Snapshot(\"aura-base\")"),
        "{creates:?}"
    );
    let next = builder
        .ensure_project("p1", dir.path(), None, false)
        .await
        .expect("cached");
    assert_eq!(next.warm, 0);
}

#[tokio::test]
async fn a_toolchain_change_is_built_before_the_start() {
    let dir = project();
    let home = tempfile::tempdir().expect("home");
    let fake = FakeProvider::new();
    let (builder, _) = builder(&fake, home.path());
    let first = builder
        .ensure_project("p1", dir.path(), None, false)
        .await
        .expect("build");

    let toolchain = "[toolchain]\nchannel = \"1.90\"\n";
    std::fs::write(dir.path().join("rust-toolchain.toml"), toolchain).expect("write");
    git(dir.path(), &["add", "-A"]);
    git(dir.path(), &["commit", "-qm", "toolchain"]);
    let next = builder
        .ensure_project("p1", dir.path(), None, false)
        .await
        .expect("rebuild");
    assert_ne!(next, first);
    assert_eq!((next.version, next.warm), (2, 0));
    let creates = fake.calls_matching("Create(");
    assert!(
        creates[2].contains("Snapshot(\"aura-base\")"),
        "{creates:?}"
    );
}

#[tokio::test]
async fn a_next_snapshot_that_fails_for_the_code_is_not_built_again_at_its_commit() {
    let dir = project();
    let home = tempfile::tempdir().expect("home");
    let (fake, builds) = failing_after(1, None);
    let (builder, _) = builder(&fake, home.path());
    let first = builder
        .ensure_project("p1", dir.path(), None, false)
        .await
        .expect("build");

    change_lockfile(dir.path(), "v2");
    builder
        .ensure_project("p1", dir.path(), None, false)
        .await
        .expect("start");
    builder.rebuilt("p1").await;
    assert_eq!(
        builds.load(Ordering::SeqCst),
        3,
        "on the last one, then the base"
    );

    let (boot, mut rx) = BootReporter::channel();
    let again = builder
        .ensure_project_reported("p1", dir.path(), None, false, &boot)
        .await
        .expect("still starts");
    assert_eq!(again, first);
    let facts = snapshot_facts(&mut rx);
    assert!(
        facts
            .iter()
            .any(|f| f.contains("starting from it, as the build at")
                && f.contains("cannot find value `x`")),
        "{facts:?}"
    );
    builder.rebuilt("p1").await;
    assert_eq!(builds.load(Ordering::SeqCst), 3, "not built again");
}
