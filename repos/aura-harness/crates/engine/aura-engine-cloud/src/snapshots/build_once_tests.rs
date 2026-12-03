//! Agents started together share one project build, which outlives the
//! start that began it and is shown to every start waiting on it; a
//! build the machine failed is tried once more, and isn't held against
//! its commit.

use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::Arc;
use std::time::Duration;

use parking_lot::Mutex;
use tokio::sync::mpsc::UnboundedReceiver;

use super::feed::{SHARED, SHARED_BUILD};
use super::tests::{builder, project, Shown};
use crate::boot::{BootEvent, BootReporter};
use crate::fake::FakeProvider;
use crate::CloudError;
use aura_core_types::VmEvent;

/// How many project builds `fake` ran.
fn project_builds(fake: &FakeProvider) -> usize {
    fake.calls()
        .iter()
        .filter(|c| c.contains("cargo fetch"))
        .count()
}

/// A fake whose project build holds at `cargo fetch` until `finish`
/// sends (30 s at most); with `began`, said once it got there.
fn held_at_cargo() -> (
    FakeProvider,
    std::sync::mpsc::Receiver<()>,
    std::sync::mpsc::Sender<()>,
) {
    let fake = FakeProvider::new();
    let (began, building) = std::sync::mpsc::channel();
    let (finish, finishing) = std::sync::mpsc::channel::<()>();
    let (began, finishing) = (Mutex::new(began), Mutex::new(finishing));
    fake.on_exec(Arc::new(move |_, command, _| {
        if command.contains("cargo fetch") {
            let _ = began.lock().send(());
            // The start's task may wait on this worker: hand it over.
            tokio::task::block_in_place(|| {
                let _ = finishing.lock().recv_timeout(Duration::from_secs(30));
            });
        }
        crate::ExecOutput::default()
    }));
    (fake, building, finish)
}

/// Wait (30 s at most) for `building` to say the build got to cargo.
async fn got_to_cargo(building: std::sync::mpsc::Receiver<()>) {
    tokio::task::spawn_blocking(move || building.recv_timeout(Duration::from_secs(30)))
        .await
        .expect("join")
        .expect("the build got to cargo");
}

/// What `rx` is shown until a waiting line that names `what`, 30 s at
/// most.
async fn shown_until_waiting_on(
    rx: &mut UnboundedReceiver<BootEvent>,
    what: &str,
) -> Vec<BootEvent> {
    let mut shown = Vec::new();
    loop {
        let event = tokio::time::timeout(Duration::from_secs(30), rx.recv())
            .await
            .unwrap_or_else(|_| panic!("no wait on {what} shown: {shown:?}"))
            .unwrap_or_else(|| panic!("closed before a wait on {what}: {shown:?}"));
        let found =
            matches!(&event, BootEvent::Waiting { what: Some(on), .. } if on.contains(what));
        shown.push(event);
        if found {
            return shown;
        }
    }
}

/// Wait (10 s at most) until every copy of `rx`'s reporter is gone.
async fn closes(rx: &mut UnboundedReceiver<BootEvent>) {
    tokio::time::timeout(Duration::from_secs(10), async {
        while rx.recv().await.is_some() {}
    })
    .await
    .unwrap_or_else(|_| panic!("a copy of the reporter is still held"));
}

#[tokio::test]
async fn starts_launched_together_share_one_project_build() {
    let dir = project();
    let home = tempfile::tempdir().expect("home");
    let fake = FakeProvider::new();
    let (builder, _) = builder(&fake, home.path());
    let start = || builder.ensure_project("p1", dir.path(), None, false);
    let (a, b, c) = tokio::join!(start(), start(), start());
    let (a, b, c) = (a.expect("a"), b.expect("b"), c.expect("c"));
    assert_eq!((&a, &b), (&b, &c), "all three use the one snapshot");
    assert_eq!(
        fake.calls_matching("SaveSnapshot(").len(),
        2,
        "the base and p1, once each"
    );
    assert_eq!(project_builds(&fake), 1, "{:?}", fake.calls());
}

#[tokio::test]
async fn every_start_waiting_on_a_build_shows_it() {
    let dir = project();
    let home = tempfile::tempdir().expect("home");
    let fake = FakeProvider::new();
    let (builder, _) = builder(&fake, home.path());
    builder.ensure_base().await.expect("base");
    let (boots, mut rxs): (Vec<_>, Vec<_>) = (0..3).map(|_| BootReporter::channel()).unzip();
    let start = |boot| builder.ensure_project_reported("p1", dir.path(), None, false, boot);
    let (a, b, c) = tokio::join!(start(&boots[0]), start(&boots[1]), start(&boots[2]));
    for built in [a, b, c] {
        built.expect("built, or reused");
    }
    let shown: Vec<Shown> = rxs.iter_mut().map(Shown::drain).collect();
    for (i, shown) in shown.iter().enumerate() {
        let facts = &shown.facts;
        assert!(
            facts.iter().any(|(key, _)| key == "builder"),
            "{i}: {facts:?}"
        );
        let lines = &shown.lines;
        assert!(
            lines
                .iter()
                .any(|line| line.starts_with("$ ") && line.contains("cargo fetch")),
            "{i}: {lines:?}"
        );
        let waits = &shown.waits;
        assert!(
            waits
                .iter()
                .flatten()
                .any(|what| what.contains("cargo fetch")),
            "{i}: {waits:?}"
        );
        assert!(shown.progressed, "{i}");
    }
    let told = shown
        .iter()
        .filter(|shown| {
            shown
                .facts
                .iter()
                .any(|(key, value)| key == SHARED_BUILD && value == SHARED)
        })
        .count();
    assert_eq!(told, 2, "all but the start that began it");
    assert_eq!(project_builds(&fake), 1, "{:?}", fake.calls());
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_start_joining_mid_build_is_shown_what_it_missed() {
    let dir = project();
    let home = tempfile::tempdir().expect("home");
    let (fake, building, finish) = held_at_cargo();
    let (builder, _) = builder(&fake, home.path());
    let first = tokio::spawn({
        let (builder, dir) = (Arc::clone(&builder), dir.path().to_path_buf());
        async move { builder.ensure_project("p1", &dir, None, false).await }
    });
    got_to_cargo(building).await;

    let (boot, mut rx) = BootReporter::channel();
    let second = tokio::spawn({
        let (builder, dir) = (Arc::clone(&builder), dir.path().to_path_buf());
        async move {
            builder
                .ensure_project_reported("p1", &dir, None, false, &boot)
                .await
        }
    });
    let shown = shown_until_waiting_on(&mut rx, "cargo fetch").await;
    let said = |test: &dyn Fn(&BootEvent) -> bool| shown.iter().any(test);
    assert!(
        said(&|event| matches!(event, BootEvent::Fact { key, .. } if key == "builder")),
        "{shown:?}"
    );
    assert!(
        said(
            &|event| matches!(event, BootEvent::Fact { key, value } if key == SHARED_BUILD && value == SHARED)
        ),
        "{shown:?}"
    );
    assert!(
        said(
            &|event| matches!(event, BootEvent::Log { line, .. } if line.starts_with("$ ") && line.contains("cargo fetch"))
        ),
        "{shown:?}"
    );

    finish.send(()).expect("finish");
    let (first, second) = (first.await.expect("join"), second.await.expect("join"));
    assert_eq!(first.expect("built"), second.expect("reused"));
    assert_eq!(project_builds(&fake), 1, "{:?}", fake.calls());
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_waiting_start_that_stops_is_let_go() {
    let dir = project();
    let home = tempfile::tempdir().expect("home");
    let (fake, building, finish) = held_at_cargo();
    let (builder, _) = builder(&fake, home.path());
    let start = |boot: BootReporter| {
        let (builder, dir) = (Arc::clone(&builder), dir.path().to_path_buf());
        tokio::spawn(async move {
            builder
                .ensure_project_reported("p1", &dir, None, false, &boot)
                .await
        })
    };
    let (began, mut began_rx) = BootReporter::channel();
    let first = start(began);
    got_to_cargo(building).await;
    let (waiting, mut waiting_rx) = BootReporter::channel();
    let second = start(waiting);
    shown_until_waiting_on(&mut waiting_rx, "cargo fetch").await;

    second.abort();
    assert!(second.await.expect_err("stopped").is_cancelled());
    closes(&mut waiting_rx).await;
    first.abort();
    assert!(first.await.expect_err("stopped").is_cancelled());
    closes(&mut began_rx).await;

    finish.send(()).expect("finish");
    builder
        .ensure_project("p1", dir.path(), None, false)
        .await
        .expect("reuses the build the stopped starts waited on");
    assert_eq!(project_builds(&fake), 1, "{:?}", fake.calls());
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_start_that_stops_waiting_leaves_its_build_to_the_next_start() {
    let dir = project();
    let home = tempfile::tempdir().expect("home");
    let (fake, building, finish) = held_at_cargo();
    let (builder, _) = builder(&fake, home.path());
    let first = tokio::spawn({
        let (builder, dir) = (Arc::clone(&builder), dir.path().to_path_buf());
        async move { builder.ensure_project("p1", &dir, None, false).await }
    });
    got_to_cargo(building).await;
    first.abort();
    assert!(first.await.expect_err("stopped").is_cancelled());
    finish.send(()).expect("finish");
    builder
        .ensure_project("p1", dir.path(), None, false)
        .await
        .expect("reuses the build the first start began");
    assert_eq!(project_builds(&fake), 1, "{:?}", fake.calls());
    assert_eq!(fake.calls_matching("SaveSnapshot(").len(), 2);
}

#[tokio::test]
async fn a_builder_boxd_does_not_find_at_first_is_waited_for() {
    let dir = project();
    let home = tempfile::tempdir().expect("home");
    let fake = FakeProvider::new();
    fake.appear_slowly(3);
    let (builder, _) = builder(&fake, home.path());
    builder
        .ensure_project("p1", dir.path(), None, false)
        .await
        .expect("built");
    assert_eq!(project_builds(&fake), 1);
    assert!(fake.machine_names().is_empty(), "both builders are gone");
}

#[tokio::test]
async fn a_build_boxd_failed_is_tried_again_at_the_same_commit() {
    let dir = project();
    let home = tempfile::tempdir().expect("home");
    let fake = FakeProvider::new();
    let (builder, _) = builder(&fake, home.path());
    builder.ensure_base().await.expect("base");
    fake.appear_slowly(1_000);
    let lost = builder
        .ensure_project("p1", dir.path(), None, false)
        .await
        .expect_err("boxd never finds the builder");
    assert!(matches!(lost, CloudError::NotFound { .. }), "{lost}");
    fake.appear_slowly(0);
    builder
        .ensure_project("p1", dir.path(), None, false)
        .await
        .expect("built at the same commit");
    assert_eq!(project_builds(&fake), 1);
}

/// A fake whose project build fails with `stderr` the first `fails`
/// times; returns it and the count of builds.
fn failing_build(stderr: &'static str, fails: usize) -> (FakeProvider, Arc<AtomicUsize>) {
    let fake = FakeProvider::new();
    let builds = Arc::new(AtomicUsize::new(0));
    let counted = Arc::clone(&builds);
    fake.on_exec(Arc::new(move |_, command, _| {
        let failed =
            command.contains("cargo fetch") && counted.fetch_add(1, Ordering::SeqCst) < fails;
        crate::ExecOutput {
            exit_code: if failed { 101 } else { 0 },
            stdout: Vec::new(),
            stderr: if failed {
                stderr.as_bytes().to_vec()
            } else {
                Vec::new()
            },
        }
    }));
    (fake, builds)
}

#[tokio::test]
async fn a_build_killed_for_memory_is_tried_once_more_on_a_fresh_builder() {
    let dir = project();
    let home = tempfile::tempdir().expect("home");
    let killed = "error: could not compile `aura-app` (lib test)\n\nCaused by:\n  \
                  process didn't exit successfully: `rustc` (signal: 9, SIGKILL: kill)\n";
    let (fake, builds) = failing_build(killed, 1);
    let (builder, ledger) = builder(&fake, home.path());
    builder
        .ensure_project("p1", dir.path(), None, false)
        .await
        .expect("the second build");
    assert_eq!(builds.load(Ordering::SeqCst), 2);
    assert_eq!(
        ledger.events("0://cloud/project/p1"),
        vec![VmEvent::Error, VmEvent::SnapshotSaved]
    );
    assert!(fake.machine_names().is_empty(), "both builders are gone");
}

#[tokio::test]
async fn a_compile_error_is_not_tried_again_and_is_quoted() {
    let dir = project();
    let home = tempfile::tempdir().expect("home");
    let compile = "error[E0063]: missing field `run_started` in initializer of `TurnExtras`\n\
                   warning: unused dependency `serde_json`\n";
    let (fake, builds) = failing_build(compile, 2);
    let (builder, _) = builder(&fake, home.path());
    let err = builder
        .ensure_project("p1", dir.path(), None, false)
        .await
        .expect_err("a compile error");
    assert_eq!(builds.load(Ordering::SeqCst), 1);
    assert!(
        err.to_string().contains("missing field `run_started`"),
        "{err}"
    );
}

#[tokio::test]
async fn a_commit_that_failed_to_build_is_not_built_again_until_it_moves() {
    let dir = project();
    let home = tempfile::tempdir().expect("home");
    let compile = "error[E0063]: missing field `run_started` in initializer of `TurnExtras`\n";
    let (fake, builds) = failing_build(compile, 1);
    let (builder, _) = builder(&fake, home.path());
    builder
        .ensure_project("p1", dir.path(), None, false)
        .await
        .expect_err("the compile error");
    let again = builder
        .ensure_project("p1", dir.path(), None, false)
        .await
        .expect_err("refused");
    assert!(
        matches!(&again, crate::CloudError::BuildFailedBefore { error, .. } if error.contains("run_started")),
        "{again}"
    );
    assert_eq!(builds.load(Ordering::SeqCst), 1, "no second builder");

    // A new commit builds again.
    std::fs::write(dir.path().join("fix.rs"), "fixed").expect("write");
    for args in [&["add", "-A"][..], &["commit", "-qm", "fix"][..]] {
        assert!(std::process::Command::new("git")
            .arg("-C")
            .arg(dir.path())
            .args(args)
            .status()
            .expect("git")
            .success());
    }
    builder
        .ensure_project("p1", dir.path(), None, false)
        .await
        .expect("built at the fix");
    assert_eq!(builds.load(Ordering::SeqCst), 2);
}
