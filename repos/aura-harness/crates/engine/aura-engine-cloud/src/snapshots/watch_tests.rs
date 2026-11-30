//! A project build's waiting line follows cargo: the crates compiled, of
//! about how many the last build on the base compiled, and the folder
//! whose workspace it is in.

use std::sync::Arc;

use super::build_watch::BuildWatch;
use super::tests::{builder, git, project};
use crate::boot::{BootEvent, BootReporter};
use crate::fake::FakeProvider;

#[test]
fn the_line_counts_crates_in_each_workspace_in_turn() {
    let dir = tempfile::tempdir().expect("dir");
    for folder in ["repos/a", "repos/b"] {
        std::fs::create_dir_all(dir.path().join(folder)).expect("mkdir");
        std::fs::write(dir.path().join(folder).join("Cargo.toml"), "[workspace]\n").expect("write");
    }
    let mut watch = BuildWatch::new(dir.path(), "", true).expecting(Some(1_840));
    assert_eq!(watch.see("    Updating crates.io index", "b1"), None);
    assert_eq!(
        watch.see("   Compiling serde v1.0.0", "b1").as_deref(),
        Some("cargo test --no-run in repos/a (1 of 2): 1 of about 1,840 crates compiled, on b1")
    );
    let finished = watch.see(
        "    Finished `test` profile [unoptimized] target(s) in 1m",
        "b1",
    );
    assert!(
        finished
            .is_some_and(|line| line.starts_with("cargo test --no-run in repos/b (2 of 2): 1 ")),
        "the next workspace"
    );
    for _ in 0..1_999 {
        watch.see("Compiling x", "b1");
    }
    assert_eq!(
        watch.see("Compiling y", "b1").as_deref(),
        Some("cargo test --no-run in repos/b (2 of 2): 2,001 crates compiled, on b1"),
        "past the estimate, none is given"
    );
    assert_eq!(watch.compiled(), 2_001);
}

#[test]
fn a_build_of_its_own_is_named_by_its_command() {
    let dir = project();
    let mut own = BuildWatch::new(dir.path(), "make all", false);
    assert_eq!(
        own.see("Compiling x", "b1").as_deref(),
        Some("`make all`: 1 crate compiled, on b1")
    );
    let mut default = BuildWatch::new(dir.path(), "cargo test", true);
    assert_eq!(
        default.see("Compiling x", "b1").as_deref(),
        Some("cargo test --no-run: 1 crate compiled, on b1")
    );
}

/// The waiting lines `rx` has received so far.
fn waits(rx: &mut tokio::sync::mpsc::UnboundedReceiver<BootEvent>) -> Vec<String> {
    std::iter::from_fn(|| rx.try_recv().ok())
        .filter_map(|event| match event {
            BootEvent::Waiting { what, .. } => what,
            _ => None,
        })
        .collect()
}

#[tokio::test]
async fn a_build_on_the_base_counts_against_the_last_one() {
    let dir = project();
    let home = tempfile::tempdir().expect("home");
    let fake = FakeProvider::new();
    fake.on_exec(Arc::new(|_, command, _| crate::ExecOutput {
        exit_code: 0,
        stdout: if command.contains("cargo fetch") {
            b"\x1b[32m   Compiling\x1b[0m x v0.1.0\n    Finished\n".to_vec()
        } else {
            Vec::new()
        },
        stderr: Vec::new(),
    }));
    let (builder, _) = builder(&fake, home.path());
    let (boot, mut rx) = BootReporter::channel();
    let first = builder
        .ensure_project_reported("p1", dir.path(), None, false, &boot)
        .await
        .expect("build");
    assert_eq!(first.crates, Some(1));
    let shown = waits(&mut rx);
    assert!(
        shown
            .iter()
            .any(|w| w.starts_with("cargo test --no-run: 1 crate compiled, on ")),
        "{shown:?}"
    );

    std::fs::write(dir.path().join("rust-toolchain.toml"), "[toolchain]\n").expect("write");
    git(dir.path(), &["add", "-A"]);
    git(dir.path(), &["commit", "-qm", "toolchain"]);
    let (boot, mut rx) = BootReporter::channel();
    builder
        .ensure_project_reported("p1", dir.path(), None, false, &boot)
        .await
        .expect("rebuild");
    let shown = waits(&mut rx);
    assert!(
        shown
            .iter()
            .any(|w| w.contains(": 1 of about 1 crates compiled, on ")),
        "{shown:?}"
    );
}
