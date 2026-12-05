//! The project's target branch setting: `aura.target` in the repo's own
//! git config (`git config --local`), shared by every worktree of the
//! repo and kept across restarts. The app edits it as the project's
//! "Target branch"; `git config aura.target <branch>` in a shell does the
//! same.

use crate::config::GIT_TIMEOUT;
use crate::error::QueueError;
use crate::git;
use std::path::Path;

/// The git config key the setting lives in.
pub const SETTING_KEY: &str = "aura.target";

/// The setting of the repo `dir` is in; `None` when unset, outside a
/// repo, or not a branch name (which is logged and ignored).
pub(super) async fn read_setting(dir: &Path) -> Option<String> {
    let out = git::run(
        dir,
        &["config", "--local", "--get", SETTING_KEY],
        GIT_TIMEOUT,
    )
    .await
    .ok()
    .filter(|out| out.ok)?;
    let value = out.stdout.trim();
    if value.is_empty() {
        return None;
    }
    if !looks_like_branch(value) {
        tracing::warn!(dir = %dir.display(), value, "{SETTING_KEY} is no branch name; it is ignored");
        return None;
    }
    Some(value.to_string())
}

/// Set the target of the repo `dir` is in to `branch`, or unset it with
/// `None` so the target is detected again ([`super`]). Surrounding
/// whitespace is dropped; an empty branch unsets it.
///
/// # Errors
/// `branch` is not a valid branch name, `dir` is in no repo, or git
/// couldn't write the config.
pub async fn set_target_setting(dir: &Path, branch: Option<&str>) -> Result<(), QueueError> {
    match branch.map(str::trim).filter(|branch| !branch.is_empty()) {
        Some(branch) => {
            check_branch(dir, branch).await?;
            ok(dir, &["config", "--local", SETTING_KEY, branch]).await
        }
        None => {
            inside_repo(dir).await?;
            let set = git::run(
                dir,
                &["config", "--local", "--get", SETTING_KEY],
                GIT_TIMEOUT,
            )
            .await?
            .ok;
            // Unsetting a key that isn't set fails; it is unset already.
            if !set {
                return Ok(());
            }
            ok(dir, &["config", "--local", "--unset-all", SETTING_KEY]).await
        }
    }
}

/// Fail unless `branch` is a branch name git accepts.
async fn check_branch(dir: &Path, branch: &str) -> Result<(), QueueError> {
    let refused = |why: &str| QueueError::Git {
        command: "check-ref-format".to_string(),
        reason: format!("{branch:?} is not a valid branch name{why}"),
    };
    if !looks_like_branch(branch) {
        return Err(refused(""));
    }
    let out = git::run(dir, &["check-ref-format", "--branch", branch], GIT_TIMEOUT).await?;
    if out.ok {
        Ok(())
    } else {
        Err(refused(&format!(": {}", out.stderr)))
    }
}

/// Fail unless `dir` is in a git repo.
async fn inside_repo(dir: &Path) -> Result<(), QueueError> {
    ok(dir, &["rev-parse", "--git-dir"]).await
}

/// `git <args>` in `dir`; its stderr as the error when it fails.
async fn ok(dir: &Path, args: &[&str]) -> Result<(), QueueError> {
    let out = git::run(dir, args, GIT_TIMEOUT).await?;
    if out.ok {
        return Ok(());
    }
    let command = args.first().copied().unwrap_or_default();
    let reason = if out.stderr.is_empty() {
        "failed".to_string()
    } else {
        out.stderr
    };
    Err(QueueError::Git {
        command: command.to_string(),
        reason,
    })
}

/// Whether `name` could be a branch name: the rules of
/// `git check-ref-format --branch` that matter for a value written into
/// commands, checked without git. Anything this passes is still checked
/// by git before it is set.
pub(crate) fn looks_like_branch(name: &str) -> bool {
    let forbidden =
        |c: char| c.is_ascii_control() || c.is_whitespace() || "~^:?*[\\'\"".contains(c);
    !name.is_empty()
        && !name.starts_with(['-', '/', '.'])
        && !name.ends_with(['/', '.'])
        && !name.ends_with(".lock")
        && !name.contains("..")
        && !name.contains("//")
        && !name.contains("@{")
        && !name.contains("/.")
        && name != "@"
        && !name.chars().any(forbidden)
}
