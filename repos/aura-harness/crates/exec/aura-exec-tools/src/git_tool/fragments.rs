//! `git_ship`'s changelog guard: in a repo that keeps changelog
//! fragments, a branch adds its entry there instead of editing a
//! changelog, where every parallel branch's entry collided.
//!
//! The repo may hold more than one project, each with its own fragment
//! folder and changelog (`changelog::Project`): the harness's
//! `repos/aura-harness/changelog.d/` and `CHANGELOG.md`, the gateway's and
//! aura-db's in their own folders under `repos/`. Only a project whose fragment folder
//! exists is guarded.
//!
//! The guard runs after the pull, so the diff from the fetched target
//! (`FETCH_HEAD`) to `HEAD` is exactly what the branch changes. It stops
//! the ship, before anything is pushed, when that diff edits a guarded
//! project's changelog and deletes none of that project's fragments.
//! Deleting a project's fragments while editing its changelog is a
//! release of that project (`aura changelog --project <it> --write`),
//! which goes through. A repo without fragment folders ships as before.

use std::path::Path;
use std::time::Duration;

use aura_exec_merge_queue::changelog::{fragment_name, Project, PROJECTS};
use tracing::info;

use super::executor::spawn_git;
use super::GitToolError;

/// Fail when `branch`'s change (`FETCH_HEAD..HEAD`) edits the changelog
/// of a project that keeps fragments, instead of adding one.
pub(super) async fn check_changelog(
    workspace: &Path,
    branch: &str,
    timeout: Duration,
) -> Result<(), GitToolError> {
    let mut guarded = Vec::new();
    for project in PROJECTS {
        let keeps = tokio::fs::metadata(workspace.join(project.fragment_dir))
            .await
            .is_ok_and(|meta| meta.is_dir());
        if keeps {
            guarded.push(project);
        }
    }
    if guarded.is_empty() {
        return Ok(());
    }
    let diffed = spawn_git(
        workspace,
        "diff",
        &["--name-status", "--no-renames", "FETCH_HEAD", "HEAD"],
        timeout,
        "diff --name-status",
    )
    .await?;
    if !diffed.status.success() {
        return Err(GitToolError::NonZeroExit {
            op: "diff --name-status",
            exit_code: diffed.status.code().unwrap_or(-1),
            stderr: String::from_utf8_lossy(&diffed.stderr).trim().to_string(),
        });
    }
    let listing = String::from_utf8_lossy(&diffed.stdout);
    let refused = edited_directly(&listing, &guarded);
    if refused.is_empty() {
        return Ok(());
    }
    info!(%branch, "the branch edits a changelog instead of adding a fragment; not shipped");
    let name = fragment_name(branch);
    let fragment = refused
        .iter()
        .map(|project| project.fragment_path(&name))
        .collect::<Vec<_>>()
        .join(" and ");
    Err(GitToolError::ChangelogEdited { fragment })
}

/// The projects among `guarded` whose changelog a `diff --name-status`
/// listing changes without deleting any of that project's fragments.
fn edited_directly(listing: &str, guarded: &[Project]) -> Vec<Project> {
    guarded
        .iter()
        .copied()
        .filter(|project| {
            let mut edits = false;
            let mut releases = false;
            for line in listing.lines() {
                let mut fields = line.split('\t');
                let (Some(status), Some(path)) = (fields.next(), fields.next()) else {
                    continue;
                };
                if path == project.changelog {
                    edits = true;
                } else if status.starts_with('D') && project.is_fragment_path(path) {
                    releases = true;
                }
            }
            edits && !releases
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn refused(listing: &str) -> Vec<&'static str> {
        edited_directly(listing, &PROJECTS)
            .into_iter()
            .map(|project| project.name)
            .collect()
    }

    #[test]
    fn only_an_edit_that_is_not_a_release_is_refused() {
        for (listing, expected) in [
            (
                "M\trepos/aura-harness/CHANGELOG.md\nA\trepos/aura-harness/src/a.rs",
                vec!["harness"],
            ),
            (
                "A\trepos/aura-harness/changelog.d/fix.md\nM\trepos/aura-harness/src/a.rs",
                vec![],
            ),
            (
                "M\trepos/aura-harness/CHANGELOG.md\nD\trepos/aura-harness/changelog.d/fix.md",
                vec![],
            ),
            (
                "M\trepos/aura-harness/CHANGELOG.md\nD\trepos/aura-harness/changelog.d/README.md",
                vec!["harness"],
            ),
            ("M\tdocs/CHANGELOG.md", vec![]),
            ("", vec![]),
        ] {
            assert_eq!(refused(listing), expected, "{listing}");
        }
    }

    #[test]
    fn each_project_is_guarded_by_its_own_fragments() {
        for (listing, expected) in [
            // The gateway's changelog edited by hand.
            (
                "M\trepos/aura-gateway/CHANGELOG.md\nM\trepos/aura-gateway/src/x.rs",
                vec!["gateway"],
            ),
            // A gateway release.
            (
                "M\trepos/aura-gateway/CHANGELOG.md\nD\trepos/aura-gateway/changelog.d/fix.md",
                vec![],
            ),
            // A gateway fragment deleted is no harness release.
            (
                "M\trepos/aura-harness/CHANGELOG.md\nD\trepos/aura-gateway/changelog.d/fix.md",
                vec!["harness"],
            ),
            // A harness release is no gateway release.
            (
                "M\trepos/aura-gateway/CHANGELOG.md\nM\trepos/aura-harness/CHANGELOG.md\nD\trepos/aura-harness/changelog.d/fix.md",
                vec!["gateway"],
            ),
            (
                "M\trepos/aura-gateway/CHANGELOG.md\nM\trepos/aura-harness/CHANGELOG.md",
                vec!["harness", "gateway"],
            ),
            ("A\trepos/aura-gateway/changelog.d/fix.md", vec![]),
        ] {
            assert_eq!(refused(listing), expected, "{listing}");
        }
    }

    #[test]
    fn a_project_without_its_folder_is_not_guarded() {
        let harness_only = [Project::HARNESS];
        assert!(edited_directly("M\trepos/aura-gateway/CHANGELOG.md", &harness_only).is_empty());
    }
}
