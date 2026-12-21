//! The repo's own changelogs: every fragment of every project (the
//! harness's `changelog.d/`, the gateway's and aura-db's under `repos/`)
//! is well formed and none repeats an entry already under `[Unreleased]`
//! in its project's changelog, which a release would then list twice.
//!
//! `git_ship` keeps agents from editing a changelog, but a direct merge
//! or a hand-resolved conflict can still put an entry back there. This
//! test runs with the workspace's tests, so the merge queue's checks and
//! CI catch it; the queue runs it alone for an entry that changes only a
//! harness or aura-db changelog. (A change to the gateway alone runs only
//! the gateway's checks, which carry the same rule for its own changelog.)

#![allow(clippy::unwrap_used, clippy::expect_used)]

use aura_exec_merge_queue::changelog::{check, ChangelogError, Fragment, Project, PROJECTS};
use std::process::Command;

#[test]
fn no_changelog_entry_is_both_in_a_fragment_and_in_the_changelog() {
    // Cargo runs tests from repos/aura-harness. A shared target can reuse
    // a binary whose compile-time manifest directory is another checkout.
    let top = std::env::current_dir().unwrap().join("../..");
    for project in PROJECTS {
        let dir = top.join(project.fragment_dir);
        if project != Project::HARNESS && !dir.is_dir() {
            continue;
        }
        let changelog = std::fs::read_to_string(top.join(project.changelog)).unwrap();
        let fragments = Fragment::read_dir(&dir).unwrap();
        if let Err(err) = check(&changelog, &fragments) {
            let hint = if matches!(err, ChangelogError::NoTitle(_)) {
                "\nStart the fragment with a heading like `### Describe the change`."
            } else {
                ""
            };
            panic!(
                "the {} changelog: {err}{hint}\n\nRun `aura changelog --check` after fixing it.",
                project.name
            );
        }
    }
}

#[test]
fn cached_binary_checks_the_checkout_it_runs_in() {
    let checkout = tempfile::tempdir().unwrap();
    let package = checkout.path().join("repos/aura-harness");
    let fragments = package.join("changelog.d");
    std::fs::create_dir_all(&fragments).unwrap();
    let entry = "### Only in the runtime checkout\n";
    std::fs::write(
        package.join("CHANGELOG.md"),
        format!("## [Unreleased]\n\n{entry}"),
    )
    .unwrap();
    std::fs::write(fragments.join("runtime-only.md"), entry).unwrap();

    let output = Command::new(std::env::current_exe().unwrap())
        .current_dir(package)
        .arg("no_changelog_entry_is_both_in_a_fragment_and_in_the_changelog")
        .arg("--nocapture")
        .output()
        .unwrap();
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert!(
        !output.status.success() && stderr.contains("runtime-only.md"),
        "{stderr}"
    );
}
