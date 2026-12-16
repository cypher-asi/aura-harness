//! Merging an entry with the target in the queue's worktree: a
//! fast-forward when it is based on the target, else one merge commit
//! made the same way every time ([`super::stamp`]), its conflicts in
//! generated files settled mechanically ([`resolve::settle`]).

use super::{stamp, GitIntegrator, Step, Stop};
use crate::entry::{short_sha, MergeEntry};
use crate::git;
use crate::report::{Failure, FailureKind};
use crate::resolve::{self, conflict_reason, Settled};
use std::path::Path;

impl GitIntegrator {
    /// Merge the entry with `target` in the worktree. Returns the commit
    /// to land and how it got there; `None` when it adds nothing.
    pub(super) async fn merge(
        &self,
        entry: &MergeEntry,
        target: &str,
    ) -> Step<Option<(String, String)>> {
        let worktree = self.repo.worktree();
        let timeout = self.config.git_timeout;
        let landed = git::run(
            &worktree,
            &["merge-base", "--is-ancestor", &entry.head, target],
            timeout,
        )
        .await?;
        if landed.ok {
            return Ok(None);
        }
        let based = git::run(
            &worktree,
            &["merge-base", "--is-ancestor", target, &entry.head],
            timeout,
        )
        .await?;
        if based.ok {
            git::ok(
                &worktree,
                &["checkout", "--detach", "--force", &entry.head],
                timeout,
            )
            .await?;
            return Ok(Some((entry.head.clone(), "fast-forward".to_string())));
        }
        self.merge_commit(entry, target).await.map(Some)
    }

    /// Merge the entry into the worktree, which is at `target` (or, in a
    /// batch, the chain so far on it), as one merge commit, made the same
    /// way every time ([`stamp`]). Returns it and how it got there.
    pub(super) async fn merge_commit(
        &self,
        entry: &MergeEntry,
        target: &str,
    ) -> Step<(String, String)> {
        let worktree = self.repo.worktree();
        let timeout = self.config.git_timeout;
        let base = git::ok(&worktree, &["rev-parse", "HEAD"], timeout).await?;
        let credit = self
            .credit
            .as_ref()
            .and_then(|credit| credit(entry.origin.agent_name.as_deref()));
        let message = stamp::merge_message(entry, credit.as_ref());
        let author = credit.as_ref().and_then(|credit| credit.author.as_ref());
        let merged = git::run_as(
            &worktree,
            &["merge", "--no-ff", "--no-edit", "-m", &message, &entry.head],
            timeout,
            author,
        )
        .await?;
        let mut how = format!("merged with {}", short_sha(target));
        if !merged.ok {
            let resolved = self.settle(&worktree, target, &merged.stderr).await?;
            how.push_str(&format!("; resolved {} mechanically", resolved.join(", ")));
        }
        crate::moved_roots::after_merge(&worktree, timeout, &mut how).await?;
        let stamp = stamp::Stamp {
            base: &base,
            head: &entry.head,
            message: &message,
            author,
        };
        let landing = stamp::restamp(&worktree, &stamp, timeout).await?;
        Ok((landing, how))
    }

    /// Settle the conflicted merge in `worktree` ([`resolve::settle`]):
    /// the generated files it resolved, or the entry fails with the
    /// conflicted files after the merge is aborted.
    async fn settle(&self, worktree: &Path, target: &str, stderr: &str) -> Step<Vec<String>> {
        let timeout = self.config.git_timeout;
        let listed = git::run(
            worktree,
            &["diff", "--name-only", "--diff-filter=U"],
            timeout,
        )
        .await?;
        let conflicted: Vec<String> = listed
            .stdout
            .lines()
            .filter(|line| !line.is_empty())
            .map(str::to_string)
            .collect();
        let settled = resolve::settle(worktree, &conflicted, &self.config).await;
        let (real, generated) = match settled {
            Ok(Settled::Resolved(files)) => return Ok(files),
            Ok(Settled::Conflict { real, generated }) => (real, generated),
            Err(error) => (vec![error.to_string()], Vec::new()),
        };
        git::run(worktree, &["merge", "--abort"], timeout).await?;
        let reason = conflict_reason(&self.config.target, target, &real, &generated, stderr);
        Err(Stop::Fail(Box::new(Failure {
            files: real,
            ..Failure::new(FailureKind::Conflict, reason)
        })))
    }
}
