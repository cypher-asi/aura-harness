//! Entries settled outside the queue: their code reached the target by a
//! push the queue didn't make (a hand merge, a PR's merge button, a
//! squash), or their branch was deleted while they waited.
//!
//! Checked right after each batch's fetch, before any worktree or check:
//! such an entry leaves the batch with its own record, and the others are
//! batched again at once. Before this, one of them ended every batch it
//! was in (`docs/merge-queue-runner.md` §10, "Pushes from outside").
//!
//! ## Invariants
//!
//! - An entry is recorded landed only when the fetched target holds its
//!   head (and, landing through PRs, its branch's tip), or GitHub says a
//!   PR of its branch at that very head was merged.
//! - An entry is removed only when the remote no longer lists its branch
//!   and nothing says it landed. Its failure says to push again.
//! - The check costs no network call for an entry whose branch is there,
//!   except one forge read per entry and head, asked again only after
//!   the target moved by a push that wasn't this queue's ([`OutsideMemo`]).

use super::batch::Fetched;
use super::{GitIntegrator, Step};
use crate::entry::{short_sha, EntryId, MergeEntry};
use crate::forge::{Forge, ForgeError, PullRequest};
use crate::git;
use crate::report::{Failure, FailureKind};
use crate::state::RunOutcome;

/// Most entries the memo remembers asking the forge about.
const MEMO_ENTRIES: usize = 256;

/// Which entries the forge was already asked about, at which target.
#[derive(Debug, Default)]
pub(super) struct OutsideMemo {
    /// The target's tip at the last check
    tip: Option<String>,
    /// Entries and heads the forge found no merged PR for since the
    /// target last moved outside the queue
    asked: Vec<(EntryId, String)>,
}

impl OutsideMemo {
    /// The target is at `tip`, and this queue's last landing was
    /// `own`: forget what was asked when the target moved by another's
    /// push since the last check.
    fn at(&mut self, tip: &str, own: Option<&str>) {
        let seen = self.tip.as_deref() == Some(tip);
        if !seen && own != Some(tip) {
            self.asked.clear();
        }
        self.tip = Some(tip.to_string());
    }

    fn was_asked(&self, entry: &MergeEntry, head: &str) -> bool {
        let asked = |(id, at): &(EntryId, String)| *id == entry.id && at == head;
        self.asked.iter().any(asked)
    }

    fn asked(&mut self, entry: &MergeEntry, head: &str) {
        if self.asked.len() >= MEMO_ENTRIES {
            self.asked.remove(0);
        }
        self.asked.push((entry.id.clone(), head.to_string()));
    }
}

impl GitIntegrator {
    /// The entries of the batch just `fetched` that need no run, each
    /// with how it ended: landed outside the queue, or removed for a
    /// deleted branch. Empty when every entry still waits to be merged.
    pub(super) async fn settled_outside(
        &self,
        entries: &[MergeEntry],
        fetched: &Fetched,
    ) -> Step<Vec<(EntryId, RunOutcome)>> {
        let forge = self
            .forge
            .as_deref()
            .filter(|_| entries.first().is_some_and(|entry| entry.remote.is_some()));
        let own = self.last_green();
        self.outside_memo().at(&fetched.target, own.as_deref());
        let mut settled = Vec::new();
        for (index, entry) in entries.iter().enumerate() {
            let gone = fetched.missing.contains(&index);
            let outcome = if gone {
                Some(self.settle_gone(forge, entry, &fetched.target).await?)
            } else {
                self.settle_present(forge, index, entry, &fetched.target)
                    .await?
            };
            if let Some(outcome) = outcome {
                tracing::info!(entry = %entry.id, branch = %entry.branch, gone, "Settled outside the queue; it leaves the batch");
                settled.push((entry.id.clone(), outcome));
            }
        }
        Ok(settled)
    }

    /// How an entry whose branch the remote no longer has ends: landed
    /// when the target holds its head or its PR was merged, else removed.
    async fn settle_gone(
        &self,
        forge: Option<&dyn Forge>,
        entry: &MergeEntry,
        target: &str,
    ) -> Step<RunOutcome> {
        if self.in_history(&entry.head, target).await? {
            return Ok(self.landed_outside(entry, target).await);
        }
        if let Some(pr) = self.merged_at(forge, entry, &entry.head).await? {
            return Ok(merged_outside(&pr, target));
        }
        let remote = entry.remote.as_deref().unwrap_or("the remote");
        Ok(RunOutcome::Failed(Failure::new(
            FailureKind::Other,
            format!(
                "branch {} was deleted from {remote} before it landed, and {} is not on {}; \
                 push it again to queue it",
                entry.branch,
                entry.short_head(),
                self.config.target
            ),
        )))
    }

    /// How an entry whose branch was fetched ends, when it needs no run:
    /// the target holds it, or its PR was merged another way (a squash, a
    /// rebase). `None` when it still waits to be merged.
    async fn settle_present(
        &self,
        forge: Option<&dyn Forge>,
        index: usize,
        entry: &MergeEntry,
        target: &str,
    ) -> Step<Option<RunOutcome>> {
        // Through a PR the branch's tip is what lands: commits pushed on
        // top of a landed head still wait.
        let tip = match forge {
            Some(_) => self.batch_tip(index).await?,
            None => None,
        };
        let head = tip.as_deref().unwrap_or(&entry.head);
        if self.in_history(&entry.head, target).await? {
            if !self.in_history(head, target).await? {
                return Ok(None);
            }
            let outcome = self.landed_outside(entry, target).await;
            if forge.is_some() {
                self.delete_branch(entry, head).await;
            }
            return Ok(Some(outcome));
        }
        if forge.is_none() || self.outside_memo().was_asked(entry, head) {
            return Ok(None);
        }
        // Optional: a forge that can't answer only leaves the entry to
        // its run, which reads its PR again.
        match self.merged_at(forge, entry, head).await {
            Ok(Some(pr)) => Ok(Some(merged_outside(&pr, target))),
            Ok(None) => {
                self.outside_memo().asked(entry, head);
                Ok(None)
            }
            Err(_) => Ok(None),
        }
    }

    /// The merged PR of `entry`'s branch whose head is `head`, if the
    /// forge has one. An unreachable forge holds; one that refuses the
    /// call is logged and finds none.
    pub(super) async fn merged_at(
        &self,
        forge: Option<&dyn Forge>,
        entry: &MergeEntry,
        head: &str,
    ) -> Step<Option<PullRequest>> {
        let Some(forge) = forge else {
            return Ok(None);
        };
        match forge.merged_pr(&entry.branch, &self.config.target).await {
            Ok(pr) => Ok(pr.filter(|pr| pr.head == head)),
            Err(ForgeError::Unavailable(why)) => Err(super::pull_request::forge_stop(
                ForgeError::Unavailable(why),
            )),
            Err(error) => {
                tracing::warn!(%error, branch = %entry.branch, "Could not ask GitHub whether a branch's PR was merged");
                Ok(None)
            }
        }
    }

    /// `entry`'s head is on the target's tip `target` by a push that
    /// wasn't this run's: merged, with the commit that brought it in.
    async fn landed_outside(&self, entry: &MergeEntry, target: &str) -> RunOutcome {
        let merged = self.landing_of(&entry.head, target).await;
        // A run of this queue cut off after its push landed it, perhaps.
        let by = match &merged {
            Some(landing) if self.made_by_queue(landing).await => "by an earlier run of the queue",
            _ => "outside the queue",
        };
        RunOutcome::Merged {
            merged: merged.unwrap_or_else(|| target.to_string()),
            note: format!(
                "landed {by}: {} is on {} at {}; nothing to merge",
                entry.short_head(),
                self.config.target,
                short_sha(target)
            ),
            pr: entry.pr.clone(),
        }
    }

    /// Whether `commit` is in `of`'s history; not when the repo lacks it.
    async fn in_history(&self, commit: &str, of: &str) -> Step<bool> {
        let args = ["merge-base", "--is-ancestor", commit, of];
        let out = git::run(&self.repo.top, &args, self.config.git_timeout).await?;
        Ok(out.ok)
    }

    fn outside_memo(&self) -> std::sync::MutexGuard<'_, OutsideMemo> {
        self.outside
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
    }
}

/// `pr` was merged on the forge, not by the queue: its entry is merged.
pub(super) fn merged_outside(pr: &PullRequest, target: &str) -> RunOutcome {
    let merged = pr.merge_commit.clone();
    RunOutcome::Merged {
        merged: merged.unwrap_or_else(|| target.to_string()),
        note: format!(
            "PR #{} was merged outside the queue; nothing to merge",
            pr.pr.number
        ),
        pr: Some(pr.pr.clone()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::entry::{MergeRequest, Origin, QueuedPush};
    use crate::state::QueueState;

    fn entry(branch: &str) -> MergeEntry {
        let mut state = QueueState::default();
        let request = MergeRequest {
            push: QueuedPush {
                branch: branch.to_string(),
                head: format!("h-{branch}"),
                remote: Some("origin".to_string()),
            },
            origin: Origin::default(),
        };
        state.enqueue(request, chrono::Utc::now());
        state.entries.remove(0)
    }

    #[test]
    fn the_forge_is_asked_again_only_after_the_target_moved_outside_the_queue() {
        let mut memo = OutsideMemo::default();
        let a = entry("a");
        memo.at("t1", None);
        assert!(!memo.was_asked(&a, "h-a"));
        memo.asked(&a, "h-a");
        memo.at("t1", None);
        assert!(memo.was_asked(&a, "h-a"), "the target stood still");
        assert!(!memo.was_asked(&a, "h-a2"), "a new head is new");
        memo.at("t2", Some("t2"));
        assert!(memo.was_asked(&a, "h-a"), "the queue's own landing");
        memo.at("t3", Some("t2"));
        assert!(!memo.was_asked(&a, "h-a"), "someone else pushed");
    }
}
