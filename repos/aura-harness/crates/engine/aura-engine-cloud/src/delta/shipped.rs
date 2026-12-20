//! A branch a cloud machine shipped, kept in the project under a ref of
//! the hub's own, so its commits can be published and landed without
//! moving a branch of the user's. A machine's work on its way into a
//! checkpoint is kept the same way ([`CARRIED_REFS`]).
//!
//! # Invariants
//!
//! - Only [`SHIPPED_REFS`] and [`CARRIED_REFS`] move: no branch, no
//!   remote-tracking ref, and neither the index nor the working tree of
//!   the project.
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

/// Where the hub keeps a machine's work while it saves it as a
/// checkpoint, `<CARRIED_REFS>/<member>`: never a branch, never pushed,
/// and gone once the checkpoint is confirmed.
pub const CARRIED_REFS: &str = "refs/aura-cloud/carried";

/// The ref `member`'s carried work is kept at, when `member` is an
/// agent id.
fn carried_ref(project: &Path, member: &str) -> CloudResult<String> {
    if aura_exec_tools::git_tool::checkpoint::is_member_id(member) {
        return Ok(format!("{CARRIED_REFS}/{member}"));
    }
    Err(repo_error(project, format!("refusing member {member:?}")))
}

/// Fetch `source_ref` from the bundle or repository at `source` into
/// [`CARRIED_REFS`]`/<member>` of `project`. Git checks that everything
/// the fetched commit reaches is in the project afterwards. Blocking.
///
/// # Errors
///
/// When a name is unsafe, or the fetch fails: an object is missing, the
/// bundle needs a commit the project lost, or it is unreadable.
pub fn fetch_carried(
    project: &Path,
    source: &Path,
    source_ref: &str,
    member: &str,
) -> CloudResult<()> {
    let kept = carried_ref(project, member)?;
    let branch = source_ref.strip_prefix("refs/heads/");
    if !branch.is_some_and(crate::workspace::is_branch_name) {
        return Err(repo_error(project, format!("refusing ref {source_ref:?}")));
    }
    let spec = format!("+{source_ref}:{kept}");
    let source = source.to_string_lossy();
    let fetch = ["fetch", "-q", "--no-tags", "--no-write-fetch-head"];
    let args = [&fetch[..], &[&*source, spec.as_str()]].concat();
    git(project, &args).map_err(|err| {
        let said: String = err.to_string().chars().take(300).collect();
        repo_error(
            project,
            format!("could not take the machine's work: {said}"),
        )
    })?;
    Ok(())
}

/// The tree of commit `commit` in `project`; `None` when the project has
/// no such commit. Blocking.
#[must_use]
pub fn tree_of(project: &Path, commit: &str) -> Option<String> {
    if !crate::workspace::is_object_id(commit) {
        return None;
    }
    let tree = git(
        project,
        &["rev-parse", "-q", "--verify", &format!("{commit}^{{tree}}")],
    );
    tree.ok().map(|tree| tree.trim().to_string())
}

/// Forget `member`'s carried work in `project`: its checkpoint holds it
/// now. Blocking.
///
/// # Errors
///
/// When the member is no agent id, or git fails.
pub fn drop_carried(project: &Path, member: &str) -> CloudResult<()> {
    let kept = carried_ref(project, member)?;
    git(project, &["update-ref", "-d", &kept])?;
    Ok(())
}
