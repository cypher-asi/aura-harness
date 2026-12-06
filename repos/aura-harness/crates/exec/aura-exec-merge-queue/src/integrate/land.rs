//! Moving the target to a checked merge without a forge: a non-forced
//! push to the remote's target, or a compare-and-swap of a local one.

use super::access::push_failed;
use super::{GitIntegrator, Step, Stop, TARGET_REF};
use crate::entry::{EntryId, MergeEntry};
use crate::git;
use crate::lease::{Fenced, RemoteLease};
use crate::report::{FailureKind, Hold, HoldKind};
use std::path::PathBuf;

/// How long a queue that lost the lease waits before it tries again.
const LEASE_RETRY: chrono::Duration = chrono::Duration::minutes(1);

/// The hold of a queue that lost the landing lease to another.
fn lease_lost() -> Hold {
    let now = chrono::Utc::now();
    Hold {
        reason: "another merge queue of this repo holds the landing lease".to_string(),
        kind: HoldKind::LeaseLost,
        since: now,
        retry_at: now + LEASE_RETRY,
        target_tip: None,
        tests: Vec::new(),
        excerpt: None,
        suspects: Vec::new(),
    }
}

impl GitIntegrator {
    /// Move the target branch from `target` to `landing`.
    pub(super) async fn land(&self, entry: &MergeEntry, landing: &str, target: &str) -> Step<()> {
        let branch = format!("refs/heads/{}", self.config.target);
        let Some(remote) = entry.remote.as_deref() else {
            return self.land_local(&branch, landing, target).await;
        };
        self.land_remote(remote, landing, &branch).await
    }

    /// Move `branch` on `remote` to `landing`, never forced: fenced on the
    /// lease when there is one. A `branch` the remote lacks is created
    /// ([`super::first`]); one that moved meanwhile is [`Stop::Moved`].
    pub(super) async fn land_remote(&self, remote: &str, landing: &str, branch: &str) -> Step<()> {
        if let Some(lease) = &self.lease {
            return self.land_fenced(lease, remote, landing, branch).await;
        }
        let spec = format!("{landing}:{branch}");
        let pushed = match self
            .remote_git(&["push", "--porcelain", remote, &spec])
            .await
        {
            Ok(pushed) => pushed,
            // A push cut off by its timeout may have landed all the same.
            Err(error) => {
                return match self.remote_holds(remote, landing).await {
                    Some(_) => Ok(()),
                    None => Err(Stop::from(error)),
                };
            }
        };
        if pushed.ok {
            return Ok(());
        }
        let said = format!("{}\n{}", pushed.stdout, pushed.stderr);
        if said.contains("non-fast-forward")
            || said.contains("fetch first")
            || said.contains("[rejected]")
        {
            return Err(Stop::Moved);
        }
        Err(push_failed(&format!("pushing to {remote}"), &pushed.stderr))
    }

    /// Move the remote's `branch` to `landing` in one push with a renewal
    /// of `lease` ([`RemoteLease::push_fenced`]): a queue that lost the
    /// lease moves nothing, and holds until it has it again.
    async fn land_fenced(
        &self,
        lease: &RemoteLease,
        remote: &str,
        landing: &str,
        branch: &str,
    ) -> Step<()> {
        match lease.push_fenced(landing, branch).await {
            Ok(Fenced::Pushed) => Ok(()),
            Ok(Fenced::Moved) => Err(Stop::Moved),
            Ok(Fenced::NotOwner) => {
                tracing::warn!(owner = %lease.owner(), "Lost the landing lease; landing nothing");
                Err(Stop::Hold(Box::new(lease_lost())))
            }
            // A push cut off by its timeout may have landed all the same.
            Err(error) => match self.remote_holds(remote, landing).await {
                Some(_) => Ok(()),
                None => Err(Stop::from(error)),
            },
        }
    }

    /// Move a local target: fast-forward its checkout when it has one,
    /// else swap the ref.
    pub(super) async fn land_local(&self, branch: &str, landing: &str, target: &str) -> Step<()> {
        let timeout = self.config.git_timeout;
        let top = &self.repo.top;
        let listed = git::ok(top, &["worktree", "list", "--porcelain"], timeout).await?;
        let Some(checkout) = checkout_of(&listed, branch) else {
            let swapped = git::run(top, &["update-ref", branch, landing, target], timeout).await?;
            return if swapped.ok { Ok(()) } else { Err(Stop::Moved) };
        };
        let status = git::ok(
            &checkout,
            &["status", "--porcelain", "--untracked-files=no"],
            timeout,
        )
        .await?;
        if !status.is_empty() {
            return Err(Stop::fail(
                FailureKind::Other,
                format!(
                    "{} is checked out with uncommitted changes at {}; commit or stash them",
                    self.config.target,
                    checkout.display()
                ),
            ));
        }
        let merged = git::run(&checkout, &["merge", "--ff-only", landing], timeout).await?;
        if merged.ok {
            Ok(())
        } else {
            Err(Stop::fail(
                FailureKind::Other,
                format!("fast-forwarding {}: {}", checkout.display(), merged.stderr),
            ))
        }
    }

    /// The tip of the remote's target when it holds `commit`.
    pub(super) async fn remote_holds(&self, remote: &str, commit: &str) -> Option<String> {
        let spec = format!("+refs/heads/{}:{TARGET_REF}", self.config.target);
        let args = [&git::FETCH_ARGS[..], &[remote, &spec]].concat();
        self.remote_ok(&args).await.ok()?;
        self.holds(TARGET_REF, commit).await
    }

    /// The ids of `entries` whose commit the target holds, with one fetch
    /// of the target for all of them (they share the first's remote);
    /// none when it can't be fetched.
    pub(super) async fn landed_among(&self, entries: &[MergeEntry]) -> Vec<EntryId> {
        let Some(first) = entries.first() else {
            return Vec::new();
        };
        let reference = match first.remote.as_deref() {
            Some(remote) => {
                let spec = format!("+refs/heads/{}:{TARGET_REF}", self.config.target);
                let args = [&git::FETCH_ARGS[..], &[remote, &spec]].concat();
                if self.remote_ok(&args).await.is_err() {
                    return Vec::new();
                }
                TARGET_REF.to_string()
            }
            None => format!("refs/heads/{}", self.config.target),
        };
        let mut landed = Vec::new();
        for entry in entries {
            if self.holds(&reference, &entry.head).await.is_some() {
                landed.push(entry.id.clone());
            }
        }
        landed
    }

    /// The commit of the target's tip `tip` that brought `head` onto it
    /// ([`git::landing_commit`]): the queue's own merge, when a run cut
    /// off after its push (or whose push reply was lost) landed it, even
    /// with the target moved on since. `None` when git can't tell.
    pub(super) async fn landing_of(&self, head: &str, tip: &str) -> Option<String> {
        git::landing_commit(&self.repo.top, head, tip, self.config.git_timeout).await
    }

    /// The tip of `reference` when it holds `commit`.
    pub(super) async fn holds(&self, reference: &str, commit: &str) -> Option<String> {
        let timeout = self.config.git_timeout;
        let top = &self.repo.top;
        let held = git::run(
            top,
            &["merge-base", "--is-ancestor", commit, reference],
            timeout,
        )
        .await
        .ok()?;
        if !held.ok {
            return None;
        }
        git::ok(top, &["rev-parse", reference], timeout).await.ok()
    }

    /// The target's tip on `remote` (`ls-remote`), else the local
    /// branch's; `None` when it can't be read.
    pub(super) async fn tip_of_target(&self, remote: Option<&str>) -> Option<String> {
        let timeout = self.config.git_timeout;
        let top = &self.repo.top;
        let branch = format!("refs/heads/{}", self.config.target);
        let Some(remote) = remote else {
            return git::ok(top, &["rev-parse", "--verify", "--quiet", &branch], timeout)
                .await
                .ok();
        };
        let listed = match self.remote_ok(&["ls-remote", remote, &branch]).await {
            Ok(listed) => listed,
            Err(error) => {
                tracing::warn!(%error, %branch, "Could not read the target on the remote");
                return None;
            }
        };
        listed.lines().find_map(|line| {
            let (sha, name) = line.split_once('\t')?;
            (name == branch).then(|| sha.to_string())
        })
    }
}

/// The worktree `worktree list --porcelain` shows with `branch` checked
/// out, if any.
pub(super) fn checkout_of(listed: &str, branch: &str) -> Option<PathBuf> {
    let mut path = None;
    for line in listed.lines() {
        if let Some(found) = line.strip_prefix("worktree ") {
            path = Some(PathBuf::from(found));
        } else if line.strip_prefix("branch ") == Some(branch) {
            return path;
        }
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn finds_the_checkout_of_a_branch() {
        let listed = "worktree /repo\nHEAD 1\nbranch refs/heads/main\n\n\
                      worktree /wt\nHEAD 2\ndetached\n";
        assert_eq!(
            checkout_of(listed, "refs/heads/main"),
            Some(PathBuf::from("/repo"))
        );
        assert_eq!(checkout_of(listed, "refs/heads/dev"), None);
    }
}
