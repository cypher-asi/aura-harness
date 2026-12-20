//! `git_commit_impl` — the underlying implementation behind
//! [`crate::git_tool::GitCommitTool`].
//!
//! Stages every change (`git add -A`) but agents' working plans
//! ([`PLANS_ANYWHERE`]) and the hub's uncommitted work a cloud machine was
//! seeded with ([`super::seed`]), checks for staged
//! content (`git diff --cached --quiet`), and creates a commit with the
//! provided message. Returns the new SHA, or `None` when there is
//! nothing to commit.

use aura_core_types::commit_credit::CommitCredit;
use std::time::Duration;

use tracing::{info, instrument};

use super::executor::{run_git_env_expect_ok, run_git_expect_ok, spawn_git};
use super::GitToolError;

/// Stage every change but plans (any `.aura/plans/`, [`PLANS_ANYWHERE`])
/// and create a commit with `message`.
/// Returns `Ok(None)` when there is nothing to commit (`git diff
/// --cached --quiet` exits 0 after staging).
#[instrument(skip_all, fields(op = "commit"))]
pub async fn git_commit_impl(
    workspace: &std::path::Path,
    message: &str,
    timeout: Duration,
) -> Result<Option<String>, GitToolError> {
    git_commit_credited(workspace, message, None, timeout).await
}

/// [`git_commit_impl`] crediting `credit`: its author (`--author`; the
/// committer stays git's own) and a `Co-authored-by:` trailer for each
/// co-author the message doesn't already name. Where git has no identity
/// (a managed cloud machine), the commit is made as the credit's author,
/// else as `aura-agent` ([`super::identity`]), instead of failing.
pub async fn git_commit_credited(
    workspace: &std::path::Path,
    message: &str,
    credit: Option<&CommitCredit>,
    timeout: Duration,
) -> Result<Option<String>, GitToolError> {
    if message.trim().is_empty() {
        return Err(GitToolError::InvalidArg {
            name: "message",
            reason: "commit message must not be empty".into(),
        });
    }

    // No `:(exclude)` pathspec for the plans: git refuses one naming a
    // path the repo ignores ("paths are ignored", exit 1), and plans are
    // often in `.git/info/exclude`. `add -A` skips ignored files on its
    // own; plans it did stage are unstaged right after.
    run_git_expect_ok(workspace, "add", &["-A", "--", "."], timeout, "add").await?;
    unstage_plans(workspace, timeout).await?;
    // A machine seeded with the hub's uncommitted work never commits it.
    super::seed::unstage_hub_seed(workspace, timeout).await?;

    let diff = spawn_git(
        workspace,
        "diff",
        &["--cached", "--quiet"],
        timeout,
        "diff --cached",
    )
    .await?;
    if diff.status.success() {
        info!("no staged changes; skipping commit");
        return Ok(None);
    }

    let message = credit.map_or_else(|| message.to_string(), |credit| credit.message(message));
    let author = credit
        .and_then(|credit| credit.author.as_ref())
        .map(|author| format!("--author={}", author.signature()));
    let mut args = vec!["-m", message.as_str()];
    args.extend(author.as_deref());
    let stand_in = super::identity::stand_in(workspace, credit, timeout).await?;
    let env = super::identity::env(stand_in.as_ref());
    run_git_env_expect_ok(workspace, "commit", &args, &env, timeout, "commit").await?;

    let sha_output =
        run_git_expect_ok(workspace, "rev-parse", &["HEAD"], timeout, "rev-parse HEAD").await?;
    let sha = String::from_utf8_lossy(&sha_output.stdout)
        .trim()
        .to_string();
    info!(%sha, "git commit created");
    Ok(Some(sha))
}

/// Every folder the plan tool writes plans in (`.aura/plans/`), at any
/// depth: in the workspace, or in a project folder below the repo's top
/// (`app/.aura/plans/…`). A commit made through the git tools never takes
/// them: they are an agent's working notes, rewritten as its todos
/// change, and would land in whatever PR it ships next. They stay in the
/// worktree; a plan meant for the repo is committed by hand.
pub(crate) const PLANS_ANYWHERE: &str = ":(glob)**/.aura/plans/**";

/// [`PLANS_ANYWHERE`] as a pathspec that leaves them out.
pub(crate) const EXCLUDE_PLANS_ANYWHERE: &str = ":(exclude,glob)**/.aura/plans/**";

/// Unstage whatever `git add` staged from any plans folder
/// ([`PLANS_ANYWHERE`]), so no plan ever lands in a commit.
async fn unstage_plans(workspace: &std::path::Path, timeout: Duration) -> Result<(), GitToolError> {
    let staged = spawn_git(
        workspace,
        "diff",
        &["--cached", "--name-only", "--", PLANS_ANYWHERE],
        timeout,
        "diff --cached plans",
    )
    .await?;
    if String::from_utf8_lossy(&staged.stdout).trim().is_empty() {
        return Ok(());
    }
    // `reset` exits 1 when the files stay changed in the worktree, which
    // is the point.
    let _ = spawn_git(
        workspace,
        "reset",
        &["-q", "HEAD", "--", PLANS_ANYWHERE],
        timeout,
        "reset plans",
    )
    .await?;
    info!("left the agent's plans out of the commit");
    Ok(())
}
