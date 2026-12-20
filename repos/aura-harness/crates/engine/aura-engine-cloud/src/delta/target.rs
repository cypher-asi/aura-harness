//! The merge queue's target, fetched here for a machine that can't.
//!
//! A managed machine's workspace has no `origin`, so the target it was
//! seeded at is the newest it ever sees by itself. Asked by the
//! machine's node, the hub fetches `origin`'s target into a ref of its
//! own, bundles the commits the machine lacks and uploads them to the
//! node ([`TARGET_PATH`]), which keeps them at [`TARGET_REFS`]`/<target>`.
//!
//! # Invariants
//!
//! - Only [`HUB_TARGET_REFS`] moves in the project: no branch, no
//!   remote-tracking ref, and neither the index nor the working tree.
//! - Only the target's own history leaves this computer: the commits
//!   `origin`'s target reaches that the commit the machine named does
//!   not. The machine names a commit the project has, or gets nothing.
//! - The fetch never asks for credentials and gives up after a minute
//!   ([`super::source`]).

use std::path::Path;

use super::source::fetch_origin;
use super::{bundle, git, has_commit, origin_url, repo_error, BRANCH_BUNDLE_LIMIT};
use crate::error::CloudResult;
use crate::workspace::{is_branch_name, is_object_id};

/// The node route that takes the target's commits: a git bundle as the
/// body, the target's name in [`TARGET_NAME_HEADER`] and its commit in
/// [`super::BRANCH_TIP_HEADER`].
pub const TARGET_PATH: &str = "/v1/workspace/target";
/// The header naming the target branch a bundle holds.
pub const TARGET_NAME_HEADER: &str = "x-aura-target";
/// Where the hub keeps `origin`'s target in the project,
/// `<HUB_TARGET_REFS>/<target>`: never a branch and never pushed.
pub const HUB_TARGET_REFS: &str = "refs/aura-cloud/target";
/// Where a machine keeps the target's commits its hub sent,
/// `<TARGET_REFS>/<target>`.
pub const TARGET_REFS: &str = "refs/aura/target";
/// Where a machine notes the commit of each branch its hub published,
/// `<PUBLISHED_REFS>/<branch>`.
pub const PUBLISHED_REFS: &str = "refs/aura/published";

/// What a machine lacks of the target.
#[derive(Clone, PartialEq, Eq)]
pub struct TargetBundle {
    /// The target's commit on `origin`
    pub tip: String,
    /// How many commits the bundle holds; `0` with no bundle
    pub commits: u64,
    /// Those commits, bundled under [`HUB_TARGET_REFS`]`/<target>`;
    /// `None` when the machine has them all
    pub bytes: Option<Vec<u8>>,
}

impl std::fmt::Debug for TargetBundle {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("TargetBundle")
            .field("tip", &self.tip)
            .field("commits", &self.commits)
            .field("bytes", &self.bytes.as_ref().map(Vec::len))
            .finish()
    }
}

/// Fetch `target` from `project`'s `origin` and bundle the commits it
/// has that `have`, the newest commit of it a machine holds, lacks.
/// Blocking.
///
/// # Errors
///
/// When a name is unsafe, the project has no `origin` or not the commit
/// `have`, the fetch fails, or the bundle is above
/// [`BRANCH_BUNDLE_LIMIT`].
pub fn target_since(project: &Path, target: &str, have: &str) -> CloudResult<TargetBundle> {
    if !is_branch_name(target) {
        return Err(repo_error(project, format!("refusing branch {target:?}")));
    }
    if !is_object_id(have) {
        return Err(repo_error(project, format!("refusing commit {have:?}")));
    }
    if origin_url(project).is_none() {
        let why = format!("the project has no `origin` to fetch {target} from");
        return Err(repo_error(project, why));
    }
    if !has_commit(project, have) {
        let why = format!("the project no longer has the commit {have} the machine has");
        return Err(repo_error(project, why));
    }
    let kept = format!("{HUB_TARGET_REFS}/{target}");
    fetch_origin(project, &format!("+refs/heads/{target}:{kept}"))
        .map_err(|why| repo_error(project, format!("could not fetch {target}: {why}")))?;
    let tip = git(project, &["rev-parse", "--verify", &format!("{kept}^{{commit}}")])?;
    let tip = tip.trim().to_string();
    let lacking = format!("^{have}");
    let counted = git(project, &["rev-list", "--count", &kept, &lacking])?;
    let commits = counted.trim().parse().unwrap_or(0);
    if commits == 0 {
        return Ok(TargetBundle {
            tip,
            commits,
            bytes: None,
        });
    }
    let bytes = bundle(project, &[&kept, &lacking])?;
    if bytes.len() as u64 > BRANCH_BUNDLE_LIMIT {
        let why = format!(
            "{target} is {} bytes ahead of the machine as a bundle, above {BRANCH_BUNDLE_LIMIT}; \
             place the agent on a new machine",
            bytes.len()
        );
        return Err(repo_error(project, why));
    }
    Ok(TargetBundle {
        tip,
        commits,
        bytes: Some(bytes),
    })
}
