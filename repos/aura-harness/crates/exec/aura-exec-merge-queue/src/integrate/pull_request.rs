//! Landing an entry through its branch's pull request.
//!
//! 1. The branch's tip is the head that gets tested: a push since the
//!    entry was queued is tested too, a force-push that dropped the
//!    queued commit fails the entry. A tip that is a merge the queue made
//!    is unwrapped to the agent's own head under it ([`super::agent_head`]).
//!    A head already on the target landed already: its open PR is closed
//!    (only looked up, never opened) and the entry is merged with nothing
//!    to merge, recording the merge that took it in.
//! 2. The queue finds or opens the PR and sets its status to pending.
//! 3. It merges the latest target in its own worktree (resolving
//!    generated files as for a push), the same commit every time
//!    ([`super::stamp`]), and runs the checks there.
//! 4. After the external GitHub checks pass (or none register) and
//!    with the target unchanged, it sets the status to success on the
//!    PR's head and on the tested merge, reads the PR once (open, at the
//!    tested head), and moves the target to the tested merge in one
//!    fenced push. GitHub marks the PR merged, as its head is now on the
//!    target. Nothing is pushed to the PR's branch. A target that
//!    requires the queue's status gets the tested merge staged on
//!    `aura-merge-queue/<target>` first, and its status must be set
//!    ([`super::stage`]).
//! 5. After the landing it deletes the branch on the remote, unless
//!    something was pushed to it since.
//!
//! ## Invariants
//!
//! - Nothing merges that the checks didn't pass on: the target moves only
//!   to the tested merge, and must not have moved since the test.
//! - Every attempt merges the agent's own head: the queue never writes
//!   to the branch, so a run tried again can't merge its own earlier
//!   merge (q874 built three nested merges that way).
//! - A problem never merges: the PR stays open with a comment saying why
//!   and a failure status, and the entry fails with the files or output.
//! - A moved branch or target is retried from the fetch
//!   ([`super::LAND_ATTEMPTS`]); a forge that can't be reached holds the
//!   queue ([`crate::HoldKind::ForgeUnavailable`]).
//! - A branch is deleted only with a lease on the commit that merged (or
//!   was abandoned), so newer work on it is never lost.

use super::agent_head::BranchHeads;
use super::{GitIntegrator, Step, Stop};
use crate::entry::{short_sha, MergeEntry};
use crate::forge::{CheckState, Forge, ForgeError, PrRequest, PrState, PullRequest};
use crate::git;
use crate::report::{Failure, FailureKind};
use crate::state::RunOutcome;

/// Most characters of output a failure comment quotes.
const COMMENT_EXCERPT_CHARS: usize = 6_000;
/// Most commit subjects a PR the queue opens lists.
const BODY_COMMITS: usize = 20;

/// A tested merge about to land through its PR.
struct Merging<'a> {
    /// The branch's heads it was tested at
    heads: &'a BranchHeads,
    /// The tested merge of the target's tip and the agent's head
    landing: &'a str,
    /// The target's tip it was made on
    target: &'a str,
    /// How it was made and checked
    note: &'a str,
}

impl GitIntegrator {
    /// Land `entry` through its PR on `forge`, the worktree being at
    /// `target`.
    pub(super) async fn attempt_pr(
        &self,
        forge: &dyn Forge,
        entry: &MergeEntry,
        target: &str,
    ) -> Step<RunOutcome> {
        let heads = self.branch_heads(entry).await?;
        // Before any PR call: a branch with no commits beyond the target
        // can't have a PR opened (GitHub refuses with "No commits
        // between"), and has nothing left to land.
        if self.on_target(&heads.agent, target).await? {
            return Ok(self.already_landed(forge, entry, &heads, target).await);
        }
        let (title, body) = self.pr_text(entry, target, &heads.agent).await?;
        let request = PrRequest {
            branch: &entry.branch,
            target: &self.config.target,
            title: &title,
            body: &body,
        };
        let pr = forge.open_or_find(&request).await.map_err(forge_stop)?;
        if pr.head != heads.tip {
            return Err(Stop::Moved);
        }
        match self.test_and_merge(forge, entry, &pr, &heads, target).await {
            Err(Stop::Fail(failure)) => {
                let failure = Box::new(Failure {
                    pr: Some(pr.pr.clone()),
                    ..*failure
                });
                self.report(forge, entry, &pr, &failure).await;
                Err(Stop::Fail(failure))
            }
            other => other,
        }
    }

    async fn test_and_merge(
        &self,
        forge: &dyn Forge,
        entry: &MergeEntry,
        pr: &PullRequest,
        heads: &BranchHeads,
        target: &str,
    ) -> Step<RunOutcome> {
        let name = &self.config.target;
        status(
            forge,
            &heads.tip,
            CheckState::Pending,
            &format!("testing the merge with {name}"),
        )
        .await;
        let tested = MergeEntry {
            head: heads.agent.clone(),
            ..entry.clone()
        };
        // Always a merge commit, the target first, even for a branch based
        // on the target: it is what the checks run on and what the target
        // moves to, unchanged.
        let (landing, how) = self.merge_commit(&tested, target).await?;
        self.feed.say(how.clone(), crate::live::Tone::Plain);
        let checked = self.check(target).await?;
        let landing_on = format!("landing on {name} through PR #{}", pr.pr.number);
        self.feed.stage(crate::live::Stage::Land, landing_on);
        let own = self
            .wait_for_checks(forge, target, [(pr.pr.number, heads.tip.as_str())])
            .await?;
        self.feed.wait_on(format!("a read of {name} on the remote"));
        self.target_unchanged(entry, target).await?;
        // The PR shows its own head as passed; the target's commit is the
        // tested merge, staged on GitHub first when the target requires
        // the queue's status (`integrate/stage.rs`).
        let approval = super::stage::Approval {
            entry,
            own,
            tip: &landing,
            text: &checked,
        };
        self.approve(forge, &approval, &[heads.tip.as_str()])
            .await?;
        if checked.contains("flaky") {
            let said = format!("The merge queue merged this with flaky tests: {checked}.");
            if let Err(error) = forge.comment(pr.pr.number, &said).await {
                tracing::warn!(%error, "Could not name the flaky tests on the PR");
            }
        }
        let note = format!("{how}; {checked}");
        let merging = Merging {
            heads,
            landing: &landing,
            target,
            note: &note,
        };
        self.merge_pr(forge, &tested, pr, &merging).await
    }

    /// Whether `head` is on the target's tip `target` already.
    pub(super) async fn on_target(&self, head: &str, target: &str) -> Step<bool> {
        let landed = crate::git::run(
            &self.repo.worktree(),
            &["merge-base", "--is-ancestor", head, target],
            self.config.git_timeout,
        )
        .await?;
        Ok(landed.ok)
    }

    /// Land `pr` at the tested merge ([`Merging`]): a fenced, non-forced
    /// push of exactly that commit to the target, so the target is only
    /// ever a commit the checks ran on, and GitHub marks the PR merged as
    /// its head is now on the target.
    ///
    /// Nothing is pushed to the PR's branch: a run tried again (the
    /// target moved, the run was cut off) merges the agent's head again,
    /// never a merge the queue made (q874 nested three). A branch whose
    /// tip is such a merge ([`BranchHeads::wrapped`]) never reaches the
    /// target, so its PR is closed with a comment once the head landed.
    ///
    /// The PR is read first: a closed one fails the entry and keeps its
    /// branch; a head other than the branch's tip as tested means someone
    /// pushed, and it is tested again. A push someone makes after that
    /// read can't reach the target: what lands is the tested merge, and
    /// the branch is deleted only while it is at the tested tip.
    async fn merge_pr(
        &self,
        forge: &dyn Forge,
        entry: &MergeEntry,
        pr: &PullRequest,
        merging: &Merging<'_>,
    ) -> Step<RunOutcome> {
        let number = pr.pr.number;
        let tip = &merging.heads.tip;
        self.feed
            .wait_on(format!("a read of PR #{number} on GitHub"));
        let now = forge.pr(number).await.map_err(forge_stop)?;
        match now.state {
            PrState::Closed => {
                return Err(Stop::fail(
                    FailureKind::Refused,
                    format!("PR #{number} was closed without merging; its branch is kept"),
                ))
            }
            PrState::Merged => {
                return Err(Stop::fail(
                    FailureKind::Refused,
                    format!("PR #{number} was merged outside the queue"),
                ))
            }
            PrState::Open if now.head != *tip => {
                tracing::info!(entry = %entry.id, now = %short_sha(&now.head), "The PR's head moved; testing it again");
                return Err(Stop::Moved);
            }
            PrState::Open => {}
        }
        let landing = merging.landing;
        self.land(entry, landing, merging.target).await?;
        if merging.heads.wrapped() {
            self.close_wrapped(forge, number, merging.heads, landing)
                .await;
        }
        self.delete_branch(entry, tip).await;
        Ok(RunOutcome::Merged {
            merged: landing.to_string(),
            note: format!(
                "PR #{number} merged as the tested {}; {}",
                short_sha(landing),
                merging.note
            ),
            pr: Some(pr.pr.clone()),
        })
    }

    /// The agent's head is already on the target's tip `target`: landed,
    /// with nothing to merge. Its open PR, if it has one, is closed
    /// (looked up only: no PR is ever opened for it) and its branch
    /// deleted while at its tip. A forge that can't be asked is logged;
    /// the entry landed either way.
    async fn already_landed(
        &self,
        forge: &dyn Forge,
        entry: &MergeEntry,
        heads: &BranchHeads,
        target: &str,
    ) -> RunOutcome {
        let name = &self.config.target;
        let (head, tip) = (heads.agent.as_str(), heads.tip.as_str());
        let pr = match forge.find_open(&entry.branch, name).await {
            Ok(pr) => pr,
            Err(error) => {
                tracing::warn!(%error, branch = %entry.branch, "Could not look up the PR of a branch that landed already");
                None
            }
        };
        if let Some(open) = pr.as_ref().filter(|pr| pr.state == PrState::Open) {
            let number = open.pr.number;
            let said = format!(
                "Already on {name} at {}: nothing is left to merge, so the merge queue closes this PR.",
                short_sha(target)
            );
            if let Err(error) = forge.close(number, &said).await {
                tracing::warn!(%error, pr = number, "Could not close a PR that landed already");
            }
        }
        self.delete_branch(entry, tip).await;
        // The queue's own merge, when a run of it landed the head and
        // was cut off before it could say so; else GitHub's.
        let merged = match self.landing_of(head, target).await {
            Some(landing) => landing,
            None => pr
                .as_ref()
                .filter(|pr| pr.state == PrState::Merged)
                .and_then(|pr| pr.merge_commit.clone())
                .unwrap_or_else(|| target.to_string()),
        };
        let via = if pr.is_some() { "" } else { ", no PR opened" };
        RunOutcome::Merged {
            merged,
            note: format!(
                "landed already: {} is on {name} at {}; nothing to merge{via}",
                short_sha(head),
                short_sha(target)
            ),
            pr: pr.map(|pr| pr.pr),
        }
    }

    /// The remote's target is still `target`; else try again. A tip that
    /// can't be read (GitHub didn't answer, q980 on 2026-12-04) isn't the
    /// entry's fault and doesn't throw its passed checks away: the landing
    /// push goes on, and it is the check that counts, as it never forces
    /// the target (a target that moved rejects it: [`Stop::Moved`]).
    pub(super) async fn target_unchanged(&self, entry: &MergeEntry, target: &str) -> Step<()> {
        match self.tip_of_target(entry.remote.as_deref()).await {
            Some(tip) if tip == target => Ok(()),
            Some(_) => Err(Stop::Moved),
            None => {
                tracing::warn!(
                    entry = %entry.id,
                    target = %self.config.target,
                    "Could not read the target on the remote before landing; the fenced push checks it"
                );
                Ok(())
            }
        }
    }

    /// Delete the entry's branch on its remote, only while it is at
    /// `expected`. A failure is logged: the merge stands either way.
    pub(super) async fn delete_branch(&self, entry: &MergeEntry, expected: &str) {
        let Some(remote) = entry.remote.as_deref() else {
            return;
        };
        self.feed
            .wait_on(format!("the deletion of branch {}", entry.branch));
        let branch = format!("refs/heads/{}", entry.branch);
        let lease = format!("--force-with-lease={branch}:{expected}");
        let spec = format!(":{branch}");
        let deleted = self
            .checked_push(remote, &["push", "--porcelain", &lease, remote, &spec])
            .await;
        match deleted {
            Ok(out) if out.ok => {
                tracing::info!(branch = %entry.branch, "Deleted the merged branch");
            }
            Ok(out) => {
                tracing::warn!(branch = %entry.branch, stderr = %out.stderr, "Kept the branch: it changed since, or could not be deleted");
            }
            Err(error) => {
                tracing::warn!(branch = %entry.branch, %error, "Could not delete the branch");
            }
        }
    }

    /// The title and description of a PR the queue opens for `entry`:
    /// its first own commit's subject, and every subject.
    pub(super) async fn pr_text(
        &self,
        entry: &MergeEntry,
        target: &str,
        head: &str,
    ) -> Step<(String, String)> {
        let range = format!("{target}..{head}");
        let subjects = git::run(
            &self.repo.top,
            &["log", "--no-merges", "--reverse", "--format=%s", &range],
            self.config.git_timeout,
        )
        .await?;
        let subjects: Vec<&str> = subjects
            .stdout
            .lines()
            .filter(|line| !line.is_empty())
            .collect();
        let title = subjects.first().map_or_else(
            || entry.branch.clone(),
            |subject| subject.chars().take(120).collect(),
        );
        let who = entry
            .origin
            .agent_name
            .as_deref()
            .map_or(String::new(), |name| format!(" for {name}"));
        let mut body = format!(
            "Opened by the aura merge queue{who} from `{}`. The queue tests this branch merged with \
             `{}` and merges it at the tested head. Don't merge it by hand.\n\n",
            entry.branch, self.config.target
        );
        for subject in subjects.iter().take(BODY_COMMITS) {
            body.push_str(&format!("- {subject}\n"));
        }
        Ok((title, body))
    }

    /// Tell the PR why it didn't merge: a comment and a failure status on
    /// its head. Logged when the forge can't be told.
    async fn report(
        &self,
        forge: &dyn Forge,
        entry: &MergeEntry,
        pr: &PullRequest,
        failure: &Failure,
    ) {
        let body = failure_comment(&entry.branch, failure);
        if let Err(error) = forge.comment(pr.pr.number, &body).await {
            tracing::warn!(%error, pr = pr.pr.number, "Could not comment on the PR");
        }
        // Never paint a newer push with the previous revision's failure.
        let first = failure.reason.lines().next().unwrap_or("failed");
        status(forge, &pr.head, CheckState::Failure, first).await;
    }
}

/// Set the queue's status; logged when it can't be.
pub(super) async fn status(forge: &dyn Forge, sha: &str, state: CheckState, text: &str) {
    if let Err(error) = forge.set_status(sha, state, text).await {
        tracing::warn!(%error, sha = %short_sha(sha), "Could not set the merge queue's status");
    }
}

/// How a forge error stops an entry: an unreachable forge holds the
/// queue, any other error fails it.
pub(super) fn forge_stop(error: ForgeError) -> Stop {
    match error {
        ForgeError::Unavailable(why) => Stop::Hold(Box::new(super::trouble::forge_hold(format!(
            "GitHub can't be reached: {why}"
        )))),
        ForgeError::Failed(why) => Stop::fail(FailureKind::Refused, why),
    }
}

/// The comment a failed entry leaves on its PR.
pub(crate) fn failure_comment(branch: &str, failure: &Failure) -> String {
    let what = match failure.kind {
        FailureKind::Conflict => "it conflicts with the target",
        FailureKind::Check => "a check failed on its merge with the target",
        FailureKind::Refused => "GitHub refused the merge",
        FailureKind::Cancelled => "it was cancelled",
        FailureKind::Other => "the queue could not land it",
    };
    let mut body = format!(
        "**The merge queue did not merge this PR:** {what}.\n\n{}\n",
        failure.reason.lines().next().unwrap_or_default()
    );
    let list = |title: &str, items: &[String]| {
        let mut text = format!("\n{title}\n");
        for item in items {
            text.push_str(&format!("- `{item}`\n"));
        }
        text
    };
    if !failure.files.is_empty() {
        body.push_str(&list("Conflicting files:", &failure.files));
    }
    if !failure.tests.is_empty() {
        body.push_str(&list("Failing tests:", &failure.tests));
    }
    if let Some(excerpt) = &failure.excerpt {
        let start = excerpt
            .chars()
            .count()
            .saturating_sub(COMMENT_EXCERPT_CHARS);
        let excerpt: String = excerpt.chars().skip(start).collect();
        body.push_str(&format!(
            "\n<details><summary>Output</summary>\n\n```text\n{excerpt}\n```\n</details>\n"
        ));
    }
    body.push_str(&format!(
        "\nFix it on this branch (`{branch}`) and ship again; the queue tests it again. \
         The PR stays open."
    ));
    body
}
