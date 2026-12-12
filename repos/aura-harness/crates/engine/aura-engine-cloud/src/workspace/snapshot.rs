//! The shell that puts the project in a snapshot builder's workspace:
//! cloned from a full bundle on a builder made from the base, or moved to
//! the build commit on one made from the project's last snapshot, from a
//! bundle of only the commits that snapshot lacks, or from none when it
//! has them all.

use super::{bad, branch, object_id, HUB_HEAD_REF, SNAPSHOT_BUNDLE};
use crate::error::CloudResult;

/// Shell run in a snapshot builder: clone the bundle uploaded to
/// [`SNAPSHOT_BUNDLE`] into the workspace and check `commit` out,
/// detached. `upstream` (`refs/remotes/origin/<branch>`, when the bundle
/// carries it) is kept, so pushes later know what `origin` has.
///
/// # Errors
///
/// When `commit` or `upstream` is not safe to run.
pub fn clone_snapshot(commit: &str, upstream: Option<&str>) -> CloudResult<String> {
    let commit = object_id(commit)?;
    let upstream = fetch_upstream(upstream)?;
    Ok(format!(
        "set -e; mkdir -p \"$AURA_WORKSPACE\"; cd \"$AURA_WORKSPACE\"; \
         git clone -q --no-checkout {SNAPSHOT_BUNDLE} .; git remote remove origin; \
         {upstream}git checkout -q --detach {commit}; \
         git update-ref {HUB_HEAD_REF} {commit}; rm -f {SNAPSHOT_BUNDLE}"
    ))
}

/// [`clone_snapshot`] for a builder made from the project's last
/// snapshot: the bundle's commits (all of them, or only those the
/// snapshot lacks) go into the workspace it already has, `commit` is
/// checked out over it, and what the last build left is kept for the
/// next (ignored files and `target`) while anything else untracked goes.
///
/// # Errors
///
/// When `commit` or `upstream` is not safe to run.
pub fn update_snapshot(commit: &str, upstream: Option<&str>) -> CloudResult<String> {
    let commit = object_id(commit)?;
    let upstream = fetch_upstream(upstream)?;
    Ok(format!(
        "set -e; cd \"$AURA_WORKSPACE\"; git bundle unbundle {SNAPSHOT_BUNDLE} >/dev/null; \
         {upstream}git checkout -q -f --detach {commit}; git clean -fdq -e /target; \
         git update-ref {HUB_HEAD_REF} {commit}; rm -f {SNAPSHOT_BUNDLE}"
    ))
}

/// [`update_snapshot`] with no bundle, for a workspace that already has
/// `commit`: it is checked out, and `upstream`, when given, set to it.
///
/// # Errors
///
/// When `commit` or `upstream` is not safe to run.
pub fn update_snapshot_in_place(commit: &str, upstream: Option<&str>) -> CloudResult<String> {
    let commit = object_id(commit)?;
    let upstream = match upstream {
        Some(name) => format!("git update-ref {} {commit}; ", upstream_ref(name)?),
        None => String::new(),
    };
    Ok(format!(
        "set -e; cd \"$AURA_WORKSPACE\"; git checkout -q -f --detach {commit}; \
         git clean -fdq -e /target; {upstream}git update-ref {HUB_HEAD_REF} {commit}"
    ))
}

/// Shell that takes `upstream` (`refs/remotes/origin/<branch>`) from the
/// snapshot bundle as it is; none without one.
fn fetch_upstream(upstream: Option<&str>) -> CloudResult<String> {
    let Some(name) = upstream else {
        return Ok(String::new());
    };
    let name = upstream_ref(name)?;
    Ok(format!("git fetch -q {SNAPSHOT_BUNDLE} '+{name}:{name}'; "))
}

/// `name`, checked to be `refs/remotes/origin/<branch>`.
fn upstream_ref(name: &str) -> CloudResult<&str> {
    let short = name
        .strip_prefix("refs/remotes/origin/")
        .ok_or_else(|| bad("upstream", name))?;
    branch(short)?;
    Ok(name)
}

#[cfg(test)]
#[path = "snapshot_tests.rs"]
mod tests;
