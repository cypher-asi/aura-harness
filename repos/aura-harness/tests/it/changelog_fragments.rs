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
use std::path::Path;

#[test]
fn no_changelog_entry_is_both_in_a_fragment_and_in_the_changelog() {
    // The project paths are the repo top's; this crate is in
    // `repos/aura-harness`.
    let top = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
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
