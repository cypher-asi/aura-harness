//! Fetching an entry and the target it merges onto, and telling a remote
//! with no target yet that the queue may start ([`super::first`]) from
//! one whose target is missing for another reason.
//!
//! A remote is **unstarted** when it lacks the target and every branch it
//! has is an agent's (`aura/...`), or it has none: an empty repo the
//! agents pushed their first branches to. Only there does the queue
//! create the target. A remote with any other branch (a `master`, a
//! `develop`, a target mistyped in the config) keeps the hold it always
//! had: there a missing target is far more likely a setting to fix than a
//! new repo, and a target made next to real history would split it.

use super::{GitIntegrator, Step, Stop, ENTRY_REF, TARGET_REF};
use crate::entry::MergeEntry;
use crate::error::QueueError;
use crate::git;
use crate::report::FailureKind;
use crate::scan::AGENT_BRANCH_PREFIX;

impl GitIntegrator {
    /// Fetch the target and the entry's branch; returns the target's tip,
    /// or `None` when the entry's remote is unstarted and the target is to
    /// be created ([`super::first`]).
    pub(super) async fn fetch(&self, entry: &MergeEntry) -> Step<Option<String>> {
        let top = &self.repo.top;
        let timeout = self.config.git_timeout;
        let target = &self.config.target;
        let target_ref = if let Some(remote) = entry.remote.as_deref() {
            let target_spec = format!("+refs/heads/{target}:{TARGET_REF}");
            let entry_spec = format!("+refs/heads/{}:{ENTRY_REF}", entry.branch);
            let args = [&git::FETCH_ARGS[..], &[remote, &target_spec, &entry_spec]].concat();
            if let Err(error) = self.remote_ok(&args).await {
                if self.unstarted(remote, &error).await? {
                    return Ok(None);
                }
                return Err(self.fetch_failed(entry, remote, error).await);
            }
            TARGET_REF.to_string()
        } else {
            format!("refs/heads/{target}")
        };
        let tip = git::run(
            top,
            &["rev-parse", "--verify", "--quiet", &target_ref],
            timeout,
        )
        .await?;
        if !tip.ok {
            return Err(self.no_local_target());
        }
        self.has_entry_commit(entry).await?;
        self.facts().base = Some(tip.stdout.clone());
        Ok(Some(tip.stdout))
    }

    /// Fails the entry when its commit isn't in the repo after its fetch.
    pub(super) async fn has_entry_commit(&self, entry: &MergeEntry) -> Step<()> {
        let commit = format!("{}^{{commit}}", entry.head);
        let args = ["rev-parse", "--verify", "--quiet", &commit];
        let head = git::run(&self.repo.top, &args, self.config.git_timeout).await?;
        if head.ok {
            return Ok(());
        }
        Err(Stop::fail(
            FailureKind::Other,
            format!(
                "commit {} of {} is gone (was the branch force-pushed?)",
                entry.short_head(),
                entry.branch
            ),
        ))
    }

    /// Whether the fetch from `remote` failed with `error` because the
    /// target is missing on a remote that is unstarted (see the module
    /// docs). A failure for any other reason is `false`, left to
    /// [`GitIntegrator::fetch_failed`].
    async fn unstarted(&self, remote: &str, error: &QueueError) -> Step<bool> {
        let QueueError::Git { reason, .. } = error else {
            return Ok(false);
        };
        let target = format!("refs/heads/{}", self.config.target);
        if !super::trouble::lacks_ref(reason, &target) {
            return Ok(false);
        }
        let listed = self.remote_ok(&["ls-remote", "--heads", remote]).await?;
        Ok(only_agent_branches(&listed, &self.config.target))
    }
}

/// Whether `ls-remote --heads` output `listed` names no branch but
/// agents' ones, and not `target` either: a remote the queue may start.
pub(crate) fn only_agent_branches(listed: &str, target: &str) -> bool {
    listed
        .lines()
        .filter_map(|line| line.split_once('\t'))
        .filter_map(|(_, name)| name.trim().strip_prefix("refs/heads/"))
        .all(|branch| branch != target && branch.starts_with(AGENT_BRANCH_PREFIX))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_a_remote_of_agent_branches_or_none_is_unstarted() {
        assert!(only_agent_branches("", "main"), "an empty repo");
        let agents = "abc\trefs/heads/aura/a-rus1\ndef\trefs/heads/aura/b-rus2\n";
        assert!(only_agent_branches(agents, "main"));
        let develop = "abc\trefs/heads/aura/a-rus1\n123\trefs/heads/develop\n";
        assert!(!only_agent_branches(develop, "main"), "real history");
        let target = "abc\trefs/heads/main\n";
        assert!(!only_agent_branches(target, "main"), "it is there");
        let aura_target = "abc\trefs/heads/aura/next\n";
        assert!(
            !only_agent_branches(aura_target, "aura/next"),
            "a target under aura/ is never created over itself"
        );
    }
}
