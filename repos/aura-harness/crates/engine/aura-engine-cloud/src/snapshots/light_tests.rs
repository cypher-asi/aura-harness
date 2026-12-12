//! A start no snapshot can host waits only for a light snapshot, and the
//! full build follows in the background on it.

use std::path::Path;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::Arc;

use super::fingerprint::fetch_command_at;
use super::tests::{git, project};
use super::{AuraBinary, SnapshotBuilder, SnapshotSettings};
use crate::boot::{BootEvent, BootReporter};
use crate::fake::FakeProvider;
use crate::fleet::MemoryLedger;
use crate::ExecOutput;
use aura_config::MachineSize;

/// `dir`'s HEAD commit.
fn head(dir: &Path) -> String {
    let out = crate::test_git::command()
        .arg("-C")
        .arg(dir)
        .args(["rev-parse", "HEAD"])
        .output()
        .expect("rev-parse");
    String::from_utf8_lossy(&out.stdout).trim().to_string()
}

/// A light-first builder of `fake` in `home`.
fn light_builder(fake: &FakeProvider, home: &Path) -> Arc<SnapshotBuilder> {
    Arc::new(SnapshotBuilder::new(
        Arc::new(fake.clone()),
        Arc::new(MemoryLedger::default()),
        SnapshotSettings {
            install: "inst-1".to_string(),
            size: MachineSize::S4x16,
            isolated: true,
            aura_version: "0.1.0".to_string(),
            binary: AuraBinary::Installed,
            request_builds: false,
            light_first: true,
        },
        home.join("cloud"),
    ))
}

/// A fake whose full builds (`cargo test`) compile one crate, and fail
/// for the code while `broken` holds; returns it and the count of them.
fn compiling(broken: Arc<AtomicBool>) -> (FakeProvider, Arc<AtomicUsize>) {
    let fake = FakeProvider::new();
    let builds = Arc::new(AtomicUsize::new(0));
    let counted = Arc::clone(&builds);
    fake.on_exec(Arc::new(move |_, command, _| {
        if !command.contains("cargo test") {
            return ExecOutput::default();
        }
        counted.fetch_add(1, Ordering::SeqCst);
        if broken.load(Ordering::SeqCst) {
            return ExecOutput {
                exit_code: 1,
                stdout: Vec::new(),
                stderr: b"error[E0425]: cannot find value `x` in this scope".to_vec(),
            };
        }
        ExecOutput {
            exit_code: 0,
            stdout: b"   Compiling x v0.1.0\n    Finished\n".to_vec(),
            stderr: Vec::new(),
        }
    }));
    (fake, builds)
}

/// The facts named `key` `rx` has received so far.
fn facts(rx: &mut tokio::sync::mpsc::UnboundedReceiver<BootEvent>, key: &str) -> Vec<String> {
    std::iter::from_fn(|| rx.try_recv().ok())
        .filter_map(|event| match event {
            BootEvent::Fact { key: k, value } if k == key => Some(value),
            _ => None,
        })
        .collect()
}

#[tokio::test]
async fn a_first_start_waits_for_a_light_snapshot_and_the_full_build_follows_on_it() {
    let dir = project();
    let home = tempfile::tempdir().expect("home");
    let (fake, builds) = compiling(Arc::new(AtomicBool::new(false)));
    let builder = light_builder(&fake, home.path());
    let light = builder
        .ensure_project("p1", dir.path(), None, false)
        .await
        .expect("light");
    assert!(light.light, "{light:?}");
    assert!(fake
        .calls()
        .iter()
        .any(|c| c.contains("cargo fetch") && !c.contains("cargo test")));

    builder.rebuilt("p1").await;
    assert_eq!(builds.load(Ordering::SeqCst), 1);
    let creates = fake.calls_matching("Create(");
    assert!(
        creates
            .last()
            .is_some_and(|c| c.contains("Snapshot(\"aura-proj-p1\")")),
        "{creates:?}"
    );
    let full = builder
        .ensure_project("p1", dir.path(), None, false)
        .await
        .expect("full, cached");
    assert!(!full.light);
    assert_eq!(
        (full.version, full.warm, full.crates, full.commit.as_ref()),
        (2, 1, Some(1), light.commit.as_ref())
    );
}

#[tokio::test]
async fn a_light_snapshot_left_by_a_closed_hub_gets_its_full_build() {
    let dir = project();
    let home = tempfile::tempdir().expect("home");
    let broken = Arc::new(AtomicBool::new(true));
    let (fake, _) = compiling(Arc::clone(&broken));
    let closed = light_builder(&fake, home.path());
    closed
        .ensure_project("p1", dir.path(), None, false)
        .await
        .expect("light");
    closed.rebuilt("p1").await;

    broken.store(false, Ordering::SeqCst);
    let hub = light_builder(&fake, home.path());
    let started = hub
        .ensure_project("p1", dir.path(), None, false)
        .await
        .expect("cached light");
    assert!(started.light);
    hub.rebuilt("p1").await;
    let full = hub
        .ensure_project("p1", dir.path(), None, false)
        .await
        .expect("full");
    assert!(!full.light, "{full:?}");
}

#[tokio::test]
async fn a_light_snapshot_whose_full_build_failed_for_the_code_is_not_built_again() {
    let dir = project();
    let home = tempfile::tempdir().expect("home");
    let (fake, builds) = compiling(Arc::new(AtomicBool::new(true)));
    let builder = light_builder(&fake, home.path());
    builder
        .ensure_project("p1", dir.path(), None, false)
        .await
        .expect("light");
    builder.rebuilt("p1").await;
    assert_eq!(
        builds.load(Ordering::SeqCst),
        2,
        "on the light one, then the base"
    );

    let (boot, mut rx) = BootReporter::channel();
    let again = builder
        .ensure_project_reported("p1", dir.path(), None, false, &boot)
        .await
        .expect("still starts");
    assert!(again.light);
    builder.rebuilt("p1").await;
    assert_eq!(builds.load(Ordering::SeqCst), 2, "not built again");
    let said = facts(&mut rx, "full build");
    assert!(
        said.iter().any(|f| f.contains("cannot find value `x`")),
        "{said:?}"
    );
}

#[tokio::test]
async fn a_build_command_of_the_users_is_built_in_full() {
    let dir = project();
    let home = tempfile::tempdir().expect("home");
    let (fake, _) = compiling(Arc::new(AtomicBool::new(false)));
    let builder = light_builder(&fake, home.path());
    let record = builder
        .ensure_project("p1", dir.path(), Some("make all"), false)
        .await
        .expect("full");
    assert!(!record.light);
    builder.rebuilt("p1").await;
    assert_eq!(fake.calls_matching("SaveSnapshot(").len(), 2);
}

#[test]
fn a_light_build_fetches_where_the_default_build_runs_cargo() {
    let dir = project();
    assert_eq!(
        fetch_command_at(dir.path(), &head(dir.path())).as_deref(),
        Some("cargo fetch")
    );

    let repo = tempfile::tempdir().expect("dir");
    let top = repo.path();
    git(top, &["init", "-q"]);
    git(top, &["config", "user.email", "t@t"]);
    git(top, &["config", "user.name", "t"]);
    git(top, &["config", "commit.gpgsign", "false"]);
    for folder in ["repos/a", "repos/b", "repos/site"] {
        std::fs::create_dir_all(top.join(folder)).expect("mkdir");
    }
    for folder in ["repos/a", "repos/b"] {
        std::fs::write(top.join(folder).join("Cargo.toml"), "[workspace]\n").expect("write");
    }
    std::fs::write(top.join("repos/site/package.json"), "{}").expect("write");
    git(top, &["add", "-A"]);
    git(top, &["commit", "-qm", "init"]);
    assert_eq!(
        fetch_command_at(top, &head(top)).as_deref(),
        Some("(cd repos/a && cargo fetch) && (cd repos/b && cargo fetch)")
    );

    std::fs::remove_dir_all(top.join("repos")).expect("rm");
    std::fs::write(top.join("package.json"), "{}").expect("write");
    git(top, &["add", "-A"]);
    git(top, &["commit", "-qm", "npm"]);
    assert_eq!(fetch_command_at(top, &head(top)), None);
}
