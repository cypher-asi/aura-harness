//! One pre-ship check on the runner: fetch the scratch ref, read the
//! target's command at the base, check the commit out in the slot's
//! worktree and run the command there with the slot's build cache.

use super::{PreshipRequest, PreshipState, PRESHIP_REFS};
use crate::checks::{run_check_in, CheckLimits, PassedChecks, BASE_ENV};
use crate::config::{preship_in, CONFIG_PATH, GIT_TIMEOUT};
use crate::git;
use crate::integrate::RepoPaths;
use std::path::Path;
use std::sync::Arc;
use std::time::{Duration, Instant};

/// The local ref a slot fetches its commit into.
const SLOT_REFS: &str = "refs/aura-queue/preship";

/// Where a runner's pre-ship checks run.
#[derive(Debug, Clone)]
pub(super) struct Work {
    pub(super) repo: RepoPaths,
    pub(super) remote: String,
    pub(super) passed: Arc<PassedChecks>,
    pub(super) jail: Option<crate::checks::CheckJail>,
}

impl Work {
    /// Check `request`'s commit in slot `k` within `left`.
    pub(super) async fn check(
        &self,
        request: &PreshipRequest,
        job: &str,
        k: usize,
        left: Duration,
    ) -> PreshipState {
        let started = Instant::now();
        match self.prepare(request, k).await {
            Ok(Some(command)) => {
                let left = left.saturating_sub(started.elapsed());
                self.run(request, job, k, &command, left).await
            }
            Ok(None) => PreshipState::NoCheck,
            Err(reason) => PreshipState::Unfinished { reason },
        }
    }

    /// Fetch the commit, read the command and check the commit out; the
    /// command, or `None` when the target names none.
    async fn prepare(&self, request: &PreshipRequest, k: usize) -> Result<Option<String>, String> {
        check_request(request)?;
        let top = &self.repo.top;
        let local = format!("{SLOT_REFS}/{k}");
        let spec = format!("+{}:{local}", request.reference);
        let mut args: Vec<&str> = git::FETCH_ARGS.to_vec();
        args.extend(["--no-write-fetch-head", &self.remote, &spec]);
        git::ok(top, &args, GIT_TIMEOUT)
            .await
            .map_err(|e| format!("could not fetch {}: {e}", request.reference))?;
        let fetched = git::ok(top, &["rev-parse", &local], GIT_TIMEOUT)
            .await
            .map_err(|e| format!("could not read {local}: {e}"))?;
        if fetched != request.head {
            return Err(format!(
                "{} moved to {fetched} before it was checked",
                request.reference
            ));
        }
        let config = format!("{}:{CONFIG_PATH}", request.base);
        let shown = git::run(top, &["show", &config], GIT_TIMEOUT)
            .await
            .map_err(|e| format!("could not read {CONFIG_PATH}: {e}"))?;
        let Some(command) = shown.ok.then(|| preship_in(&shown.stdout)).flatten() else {
            return Ok(None);
        };
        prepare_tree(top, &self.repo.preship(k), &request.head)
            .await
            .map_err(|e| format!("could not check {} out: {e}", request.head))?;
        Ok(Some(command))
    }

    async fn run(
        &self,
        request: &PreshipRequest,
        job: &str,
        k: usize,
        command: &str,
        left: Duration,
    ) -> PreshipState {
        let env = [
            (
                "CARGO_TARGET_DIR".to_string(),
                self.repo.preship_cache(k).display().to_string(),
            ),
            (BASE_ENV.to_string(), request.base.clone()),
        ];
        let tree = self.repo.preship(k);
        let log = self.repo.preship_log(k);
        tracing::info!(id = %job, branch = %request.branch, head = %request.head, slot = k, %command, "Pre-ship check started");
        let started = Instant::now();
        let limits = CheckLimits::from(left);
        let ran = run_check_in(self.jail.as_ref(), &tree, (command, limits), &log, &env).await;
        let secs = started.elapsed().as_secs();
        match ran {
            Ok(()) => {
                self.keep_pass(request, command).await;
                PreshipState::Passed {
                    command: command.to_string(),
                    secs,
                }
            }
            Err(failure) if failure.exited => PreshipState::Failed {
                command: command.to_string(),
                output: failure.reason,
                secs,
            },
            Err(failure) => PreshipState::Unfinished {
                reason: first_line(&failure.reason).to_string(),
            },
        }
    }

    /// Keep that `command` passed on `request`'s commit, by its tree and
    /// the full id of its base, for the queue's run of the same code. A
    /// pass whose ids can't be read is only not kept.
    async fn keep_pass(&self, request: &PreshipRequest, command: &str) {
        let top = &self.repo.top;
        let tree = format!("{}^{{tree}}", request.head);
        let base = format!("{}^{{commit}}", request.base);
        let read = (
            git::ok(top, &["rev-parse", "--verify", &tree], GIT_TIMEOUT).await,
            git::ok(top, &["rev-parse", "--verify", &base], GIT_TIMEOUT).await,
        );
        match read {
            (Ok(tree), Ok(base)) => self.passed.record(tree.trim(), base.trim(), command),
            (Err(error), _) | (_, Err(error)) => {
                tracing::debug!(%error, head = %request.head, "A passing pre-ship check isn't kept");
            }
        }
    }
}

/// Refuse a request that isn't a scratch ref and two commit ids, so
/// nothing an asker sends reaches git as an option or another ref.
fn check_request(request: &PreshipRequest) -> Result<(), String> {
    let name = request.reference.strip_prefix(PRESHIP_REFS).unwrap_or("");
    let fine_name = !name.is_empty()
        && !name.contains("..")
        && name
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, '/' | '-' | '_' | '.'));
    if !fine_name {
        return Err(format!("{} is not a pre-ship ref", request.reference));
    }
    for (what, id) in [("head", &request.head), ("base", &request.base)] {
        let is_id = (7..=64).contains(&id.len()) && id.chars().all(|c| c.is_ascii_hexdigit());
        if !is_id {
            return Err(format!("the {what} {id} is not a commit id"));
        }
    }
    Ok(())
}

/// `tree` at `at`, made when it isn't a worktree; ignored files (the
/// build cache's links) stay.
async fn prepare_tree(top: &Path, tree: &Path, at: &str) -> Result<(), crate::QueueError> {
    if !tree.join(".git").exists() {
        git::run(top, &["worktree", "prune"], GIT_TIMEOUT).await?;
        if tree.exists() {
            tokio::fs::remove_dir_all(tree)
                .await
                .map_err(|e| crate::QueueError::io(tree, e))?;
        }
        if let Some(parent) = tree.parent() {
            tokio::fs::create_dir_all(parent)
                .await
                .map_err(|e| crate::QueueError::io(parent, e))?;
        }
        let path = tree.display().to_string();
        git::ok(
            top,
            &["worktree", "add", "--detach", &path, at],
            GIT_TIMEOUT,
        )
        .await?;
        return Ok(());
    }
    git::run(tree, &["merge", "--abort"], GIT_TIMEOUT).await?;
    git::ok(tree, &["checkout", "--detach", "--force", at], GIT_TIMEOUT).await?;
    git::ok(tree, &["reset", "--hard", at], GIT_TIMEOUT).await?;
    git::ok(tree, &["clean", "-fd"], GIT_TIMEOUT).await?;
    Ok(())
}

fn first_line(text: &str) -> &str {
    text.lines().next().unwrap_or_default()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn request(reference: &str, head: &str) -> PreshipRequest {
        PreshipRequest {
            branch: "aura/x".to_string(),
            head: head.to_string(),
            base: "0123456789abcdef".to_string(),
            reference: reference.to_string(),
            limit_secs: None,
        }
    }

    #[test]
    fn only_scratch_refs_and_commit_ids_are_taken() {
        let good = "0123456789abcdef0123";
        assert!(check_request(&request("refs/aura-preship/aura/fix-rus1", good)).is_ok());
        for bad in [
            "refs/heads/main",
            "refs/aura-preship/",
            "refs/aura-preship/../heads/main",
            "refs/aura-preship/a b",
            "--upload-pack=x",
        ] {
            assert!(check_request(&request(bad, good)).is_err(), "{bad}");
        }
        assert!(check_request(&request("refs/aura-preship/aura/x", "--all")).is_err());
    }
}
