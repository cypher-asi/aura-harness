//! Which project a folder belongs to: the project in that folder, else
//! the one whose folder holds it within the same git checkout, so a
//! subfolder of a project's repo never becomes a second project.

use super::Project;
use std::path::Path;

/// Whether the project in the canonical folder `project` covers the
/// canonical folder `folder`: it is that folder, or holds it and sits at
/// or below the top of the git checkout `folder` is in. A folder outside
/// git, or in a checkout of its own below `project` (a worktree, a nested
/// repo), is covered only by a project in that very folder.
fn project_covers(project: &Path, folder: &Path) -> bool {
    if project == folder {
        return true;
    }
    if !folder.starts_with(project) {
        return false;
    }
    checkout_top(folder).is_some_and(|top| project.starts_with(top))
}

/// Of `projects`, removed ones included, the one covering the canonical
/// folder `folder` ([`project_covers`]): the deepest, so a project in
/// `folder` itself comes first.
pub(super) fn covering_project<'a>(projects: &'a [Project], folder: &Path) -> Option<&'a Project> {
    projects
        .iter()
        .filter(|project| project_covers(&project.folder, folder))
        .max_by_key(|project| project.folder.components().count())
}

/// The nearest folder at or above `folder` with a `.git` in it: a
/// directory in a clone, a file in a worktree.
fn checkout_top(folder: &Path) -> Option<&Path> {
    folder.ancestors().find(|dir| dir.join(".git").exists())
}
