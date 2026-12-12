//! The node's side of a jailed check: the repository's source copy in the
//! jail, and the commits a check needs pushed into it.
//!
//! The source is a bare repository the node owns and the build user can
//! only read. It is made once from the node's clone with
//! `git clone --bare --local`, which hardlinks the objects rather than
//! copying them, and is never garbage collected: the build user's clones
//! borrow its objects (`alternates`), so an object they hold must not go.

use std::path::{Path, PathBuf};
use std::time::Duration;

use crate::git;

/// Longest making the source may take: hardlinking, or else copying, the
/// whole repository.
const CLONE_TIMEOUT: Duration = Duration::from_secs(10 * 60);
/// Longest a push of a check's commits may take.
const PUSH_TIMEOUT: Duration = Duration::from_secs(5 * 60);
/// Longest a read of the node's tree may take.
const READ_TIMEOUT: Duration = Duration::from_secs(60);

/// What the node read of the tree a check runs in.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct NodeTree {
    /// The commit checked out
    pub commit: String,
    /// The repository's common git dir
    pub common: PathBuf,
    /// The checked folder's path inside the tree (`""` at its top)
    pub prefix: String,
}

/// Read `dir`'s commit, common git dir and place in its tree.
///
/// # Errors
/// `dir` isn't in a git tree with a commit checked out.
pub(super) async fn read_tree(dir: &Path) -> Result<NodeTree, String> {
    let read = |args: &'static [&'static str]| async move {
        git::ok(dir, args, READ_TIMEOUT)
            .await
            .map(|out| out.trim().to_string())
            .map_err(|e| format!("reading {}: {e}", dir.display()))
    };
    let commit = read(&["rev-parse", "--verify", "HEAD^{commit}"]).await?;
    let common = read(&["rev-parse", "--path-format=absolute", "--git-common-dir"]).await?;
    let prefix = read(&["rev-parse", "--show-prefix"]).await?;
    Ok(NodeTree {
        commit,
        common: PathBuf::from(common),
        prefix: prefix.trim_end_matches('/').to_string(),
    })
}

/// Make the source at `source` from the clone whose common dir is
/// `common`, unless it is made already.
///
/// # Errors
/// git couldn't clone or configure it.
pub(super) async fn ensure_source(common: &Path, source: &Path) -> Result<(), String> {
    if source.join("HEAD").is_file() {
        return Ok(());
    }
    let from = common.display().to_string();
    let to = source.display().to_string();
    let parent = source.parent().unwrap_or(source);
    git::ok(
        parent,
        &["clone", "--bare", "--local", "--quiet", &from, &to],
        CLONE_TIMEOUT,
    )
    .await
    .map_err(|e| format!("making the jail's source copy: {e}"))?;
    for (key, value) in [
        ("gc.auto", "0"),
        ("receive.autogc", "false"),
        ("maintenance.auto", "false"),
        ("core.sharedRepository", "0644"),
    ] {
        git::ok(source, &["config", key, value], READ_TIMEOUT)
            .await
            .map_err(|e| format!("configuring the jail's source copy: {e}"))?;
    }
    Ok(())
}

/// Push `tree`'s commit, and each of `also` that names a commit, into
/// `source` under `refs/check/<key>/`, replacing what a check of the same
/// tree left there. Returns the commits it pushed besides `commit`, by
/// name.
///
/// # Errors
/// git refused the push.
pub(super) async fn push_commits(
    dir: &Path,
    source: &Path,
    key: &str,
    (commit, also): (&str, &[(&str, &str)]),
) -> Result<Vec<(String, String)>, String> {
    let mut specs = vec![format!("{commit}:refs/check/{key}/head")];
    let mut pushed = Vec::new();
    for (name, value) in also {
        let spec = format!("{value}^{{commit}}");
        let Ok(found) = git::ok(
            dir,
            &["rev-parse", "--verify", "--quiet", &spec],
            READ_TIMEOUT,
        )
        .await
        else {
            continue;
        };
        let found = found.trim().to_string();
        specs.push(format!("{found}:refs/check/{key}/{name}"));
        pushed.push(((*name).to_string(), found));
    }
    let to = source.display().to_string();
    let mut args = vec!["push", "--quiet", "--force", "--no-verify", &to];
    args.extend(specs.iter().map(String::as_str));
    git::ok(dir, &args, PUSH_TIMEOUT)
        .await
        .map_err(|e| format!("pushing the commit to check into the jail: {e}"))?;
    Ok(pushed)
}
