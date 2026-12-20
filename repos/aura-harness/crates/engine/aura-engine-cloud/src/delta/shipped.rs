//! A branch a cloud machine shipped, kept in the project under a ref of
//! the hub's own, so its commits can be published and landed without
//! moving a branch of the user's.
//!
//! # Invariants
//!
//! - Only [`SHIPPED_REFS`] moves: no branch, no remote-tracking ref, and
//!   neither the index nor the working tree of the project.
//! - The commit the machine said it shipped must be on the branch the
//!   machine sent; a commit that is merely somewhere in the project is
//!   refused, so a machine can't have another commit of the project
//!   published under its branch's name.

use std::path::Path;

use super::{git, repo_error};
use crate::error::CloudResult;

/// Where the hub keeps the branches its machines shipped,
/// `<SHIPPED_REFS>/<branch>`: never a branch and never pushed.
pub const SHIPPED_REFS: &str = "refs/aura-cloud/shipped";

/// Fetch `branch` from the bundle at `bundle` into
/// [`SHIPPED_REFS`]`/<branch>` of `project`, and check that it holds
/// `head`. Blocking.
///
/// # Errors
///
/// When a name is unsafe, the bundle can't be fetched (it needs a commit
/// the project lost, or is unreadable), or the fetched branch doesn't
/// hold `head`.
pub fn fetch_shipped(project: &Path, bundle: &Path, branch: &str, head: &str) -> CloudResult<()> {
    if !crate::workspace::is_branch_name(branch) {
        return Err(repo_error(project, format!("refusing branch {branch:?}")));
    }
    if !crate::workspace::is_object_id(head) {
        return Err(repo_error(project, format!("refusing commit {head:?}")));
    }
    let kept = format!("{SHIPPED_REFS}/{branch}");
    let spec = format!("+refs/heads/{branch}:{kept}");
    let bundle = bundle.to_string_lossy();
    let fetch = ["fetch", "-q", "--no-tags", "--no-write-fetch-head"];
    let args = [&fetch[..], &[&*bundle, spec.as_str()]].concat();
    git(project, &args).map_err(|err| {
        let said = err.to_string();
        let why = if said.contains("prerequisite") {
            "the project no longer has the commit the machine started from".to_string()
        } else {
            said.chars().take(300).collect()
        };
        repo_error(
            project,
            format!("could not take {branch} from the machine: {why}"),
        )
    })?;
    git(project, &["merge-base", "--is-ancestor", head, &kept]).map_err(|_| {
        repo_error(
            project,
            format!("the machine's {branch} does not hold the commit {head} it shipped"),
        )
    })?;
    Ok(())
}
