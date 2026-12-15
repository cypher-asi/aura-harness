//! The snapshot defaults for a repo of projects under `repos/`.

use super::tests::project;
use super::{default_build_command, project_fingerprint};

#[test]
fn a_repo_of_projects_builds_each_workspace_and_hashes_their_lockfiles() {
    let dir = tempfile::tempdir().expect("dir");
    let top = dir.path();
    for folder in ["repos/aura-harness", "repos/aura-gateway"] {
        std::fs::create_dir_all(top.join(folder)).expect("mkdir");
        std::fs::write(top.join(folder).join("Cargo.toml"), "[workspace]\n").expect("write");
        std::fs::write(top.join(folder).join("Cargo.lock"), "v1").expect("write");
    }
    std::fs::create_dir_all(top.join("repos/aura-db")).expect("mkdir");
    assert_eq!(
        default_build_command(top),
        "(cd repos/aura-gateway && cargo fetch && cargo test --workspace --no-run) && \
         (cd repos/aura-harness && cargo fetch && cargo test --workspace --no-run)",
        "each Cargo workspace, none for a folder without one"
    );
    let before = project_fingerprint(top, "base1", "build");
    std::fs::write(top.join("repos/aura-gateway/Cargo.lock"), "v2").expect("write");
    assert_ne!(before, project_fingerprint(top, "base1", "build"));
}

#[test]
fn a_repo_of_one_project_keeps_its_fingerprint() {
    // Pinned: a repo without `repos/` must fingerprint as before, so its
    // snapshots stay current.
    let dir = project();
    let with = project_fingerprint(dir.path(), "base1", "cargo build");
    std::fs::create_dir_all(dir.path().join("src/repos")).expect("mkdir");
    assert_eq!(
        with,
        project_fingerprint(dir.path(), "base1", "cargo build")
    );
}
