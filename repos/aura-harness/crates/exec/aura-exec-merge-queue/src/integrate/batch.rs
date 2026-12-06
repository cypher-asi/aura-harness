//! Landing a batch: several entries tested as one merge
//! ([`crate::batch`], `docs/merge-queue-runner.md` §7).
//!
//! 1. Fetch the target and every entry's branch, each into a ref of its
//!    own under `refs/aura-queue/batch/`.
//! 2. Build the chain on the target's tip in the queue's worktree: one
//!    merge commit per entry, made as a single landing makes it
//!    ([`GitIntegrator::merge_commit`], generated files resolved). An
//!    entry that can't join (it conflicts, its commit is gone, it is on
//!    the target already) ends the chain; it runs on its own later.
//! 3. Run the checks once, on the chain's tip.
//! 4. Passed: read every PR once (it must be open at the head it was
//!    tested at), check the target didn't move, and push the tip to the
//!    target, once. Nothing is pushed to the PRs' branches: GitHub marks
//!    each PR merged as its head is now on the target.
//!
//! ## Invariants
//!
//! - The target moves only from the tip the chain was built on to the
//!   chain's tested tip, by one unforced push or compare-and-swap
//!   ([`GitIntegrator::land`]): never to an untested link.
//! - A batch that fails its checks, or can't be built or landed, lands
//!   nothing and tells no PR it failed: its entries go back, and only an
//!   entry run on its own is failed ([`BatchOutcome`]).
//! - A moved target or branch is retried from the fetch, as for one entry
//!   ([`super::LAND_ATTEMPTS`]).

use super::pull_request::{forge_stop, status};
use super::{GitIntegrator, Step, Stop, LAND_ATTEMPTS, TARGET_REF};
use crate::batch::BatchOutcome;
use crate::entry::{short_sha, MergeEntry};
use crate::forge::{CheckState, Forge, PrRequest, PrState, PullRequest};
use crate::git;
use crate::live::{Stage, Tone};
use crate::state::RunOutcome;

/// Where each entry's branch is fetched to: `<BATCH_REF>/<index>`.
const BATCH_REF: &str = "refs/aura-queue/batch";

/// One entry joined to the chain.
pub(super) struct Link {
    /// The entry, at the head that was tested
    pub(super) entry: MergeEntry,
    /// Its merge commit in the chain
    pub(super) merged: String,
    /// How it merged
    how: String,
    /// Its PR, when it lands through one
    pr: Option<PullRequest>,
}

impl GitIntegrator {
    /// The batch size, pipeline depth and leaf count the target's config
    /// file sets, read at the target as last fetched; all 1 when it can't
    /// be read.
    pub(super) async fn configured_batch(&self) -> (usize, usize, usize) {
        let at = match self.resolve(TARGET_REF).await {
            Ok(Some(_)) => TARGET_REF.to_string(),
            _ => format!("refs/heads/{}", self.config.target),
        };
        match self.checks_at(&at, &self.repo.worktree()).await {
            Ok(config) => (config.batch, config.pipeline, config.leaves),
            Err(_) => (1, 1, 1),
        }
    }

    /// Land `entries` as one tested merge, as far as they go.
    /// Every entry of the batch hears its steps ([`crate::live`]).
    pub(super) async fn land_batch(&self, entries: &[MergeEntry]) -> BatchOutcome {
        self.land_chained(entries, entries.len()).await
    }

    /// Land `entries` as batches of `segment` checked at once, as far as
    /// they go ([`crate::batch`], "Pipelines").
    pub(super) async fn land_pipeline(
        &self,
        entries: &[MergeEntry],
        segment: usize,
    ) -> BatchOutcome {
        self.land_chained(entries, segment).await
    }

    async fn land_chained(&self, entries: &[MergeEntry], segment: usize) -> BatchOutcome {
        self.feed.begin(entries);
        let outcome = self.try_batch(entries, segment).await;
        let landed = match &outcome {
            BatchOutcome::Landed(done) | BatchOutcome::Partly { landed: done, .. } => {
                !done.is_empty()
            }
            _ => false,
        };
        let said = if landed {
            "the batch landed"
        } else {
            "the batch ended; its entries run again"
        };
        let tone = if landed { Tone::Good } else { Tone::Plain };
        self.feed.say(said, tone);
        self.feed.end(landed);
        outcome
    }

    async fn try_batch(&self, entries: &[MergeEntry], segment: usize) -> BatchOutcome {
        for _ in 0..LAND_ATTEMPTS {
            let said = format!(
                "merging a batch of {} with {}",
                entries.len(),
                self.config.target
            );
            self.feed.stage(Stage::Merge, said);
            match self.attempt_batch(entries, segment).await {
                Ok(outcome) => return outcome,
                Err(Stop::Moved) => {
                    tracing::info!(
                        entries = entries.len(),
                        "The target or a branch moved under a batch; trying again"
                    );
                }
                Err(Stop::Hold(hold)) => return BatchOutcome::Held(*hold),
                Err(Stop::Fail(failure)) => {
                    tracing::info!(reason = %failure.reason, "A batch could not be landed; the next entry runs on its own");
                    return BatchOutcome::Single;
                }
            }
        }
        BatchOutcome::Single
    }

    async fn attempt_batch(&self, entries: &[MergeEntry], segment: usize) -> Step<BatchOutcome> {
        let target = self.fetch_batch(entries).await?;
        let config = self.checks_at(&target, &self.repo.worktree()).await?;
        let (segment, total) = sizes(entries.len(), segment, &config);
        let entries = entries.get(..total).unwrap_or(entries);
        let Some(first) = entries.first().filter(|_| entries.len() >= 2) else {
            return Ok(BatchOutcome::Single);
        };
        self.prepare_worktree(&target).await?;
        let forge = self.forge_for(first, &target).await?;
        let chain = self.chain(forge.as_deref(), entries, 0, &target).await?;
        if chain.len() < 2 {
            return Ok(BatchOutcome::Single);
        }
        if chain.len() > segment {
            return self
                .check_pipeline(forge.as_deref(), &chain, segment, &target)
                .await;
        }
        tracing::info!(entries = chain.len(), target = %short_sha(&target), "Testing a batch");
        let checked = match self.check_batch(&target).await {
            Ok(checked) => checked,
            Err(Stop::Fail(failure)) => {
                return Ok(BatchOutcome::Failed {
                    tried: chain.len(),
                    failure: *failure,
                })
            }
            Err(other) => return Err(other),
        };
        self.land_chain(forge.as_deref(), &chain, &target, &checked)
            .await
    }

    /// Fetch the target and every entry's branch; returns the target's
    /// tip. Without a remote, the local target's tip.
    pub(super) async fn fetch_batch(&self, entries: &[MergeEntry]) -> Step<String> {
        let target = &self.config.target;
        let (reference, remote) = match entries.first().and_then(|e| e.remote.as_deref()) {
            Some(remote) => (TARGET_REF.to_string(), remote),
            None => (format!("refs/heads/{target}"), ""),
        };
        if !remote.is_empty() {
            let mut specs = vec![format!("+refs/heads/{target}:{TARGET_REF}")];
            for (index, entry) in entries.iter().enumerate() {
                specs.push(format!("+refs/heads/{}:{BATCH_REF}/{index}", entry.branch));
            }
            let mut args: Vec<&str> = git::FETCH_ARGS.to_vec();
            args.push(remote);
            args.extend(specs.iter().map(String::as_str));
            if let Err(error) = self.remote_ok(&args).await {
                return Err(batch_fetch_failed(error, target));
            }
        }
        let tip = self.resolve(&reference).await?.ok_or_else(|| {
            Stop::fail(
                crate::report::FailureKind::Other,
                format!("the target branch {target} does not exist"),
            )
        })?;
        self.facts().base = Some(tip.clone());
        Ok(tip)
    }

    /// The commit `spec` names, if it names one.
    async fn resolve(&self, spec: &str) -> Step<Option<String>> {
        let out = git::run(
            &self.repo.top,
            &["rev-parse", "--verify", "--quiet", spec],
            self.config.git_timeout,
        )
        .await?;
        Ok(out.ok.then_some(out.stdout))
    }

    /// Join every entry it can to the chain on `target` (the worktree's
    /// head), in order, stopping at the first that can't join. `first` is
    /// the first entry's place among those [`Self::fetch_batch`] fetched.
    pub(super) async fn chain(
        &self,
        forge: Option<&dyn Forge>,
        entries: &[MergeEntry],
        first: usize,
        target: &str,
    ) -> Step<Vec<Link>> {
        let mut chain = Vec::with_capacity(entries.len());
        for (index, entry) in entries.iter().enumerate() {
            match self.link(forge, first + index, entry, target).await {
                Ok(Some(link)) => chain.push(link),
                Ok(None) => break,
                Err(Stop::Fail(failure)) => {
                    tracing::info!(entry = %entry.id, reason = %failure.reason, "Ends the batch; it runs on its own");
                    break;
                }
                Err(other) => return Err(other),
            }
        }
        Ok(chain)
    }

    /// Merge entry `index` onto the chain so far (the worktree's head);
    /// `None` when it can't join: its commit is gone, or on the target.
    async fn link(
        &self,
        forge: Option<&dyn Forge>,
        index: usize,
        entry: &MergeEntry,
        target: &str,
    ) -> Step<Option<Link>> {
        let Some(head) = self.batch_head(forge.is_some(), index, entry).await? else {
            return Ok(None);
        };
        if self.on_target(&head, target).await? {
            return Ok(None);
        }
        let tested = MergeEntry {
            head,
            ..entry.clone()
        };
        let pr = match forge {
            Some(forge) => Some(self.open_pr(forge, &tested, target).await?),
            None => None,
        };
        let (merged, how) = self.merge_commit(&tested, target).await?;
        Ok(Some(Link {
            entry: tested,
            merged,
            how,
            pr,
        }))
    }

    /// The head entry `index` is tested at: through a PR, its branch's
    /// tip as fetched, which must still hold the queued commit; by push,
    /// the queued commit. `None` when that is gone, or when the tip is a
    /// merge the queue made: the entry then runs on its own, which lands
    /// the agent's head under it ([`super::agent_head`]).
    async fn batch_head(
        &self,
        through_pr: bool,
        index: usize,
        entry: &MergeEntry,
    ) -> Step<Option<String>> {
        let queued = format!("{}^{{commit}}", entry.head);
        if !through_pr {
            return self.resolve(&queued).await;
        }
        let Some(tip) = self.resolve(&format!("{BATCH_REF}/{index}")).await? else {
            return Ok(None);
        };
        if self.made_by_queue(&tip).await {
            return Ok(None);
        }
        let holds = git::run(
            &self.repo.top,
            &["merge-base", "--is-ancestor", &entry.head, &tip],
            self.config.git_timeout,
        )
        .await?;
        Ok(holds.ok.then_some(tip))
    }

    /// Find or open `entry`'s PR and mark its head as being tested.
    async fn open_pr(
        &self,
        forge: &dyn Forge,
        entry: &MergeEntry,
        target: &str,
    ) -> Step<PullRequest> {
        let (title, body) = self.pr_text(entry, target, &entry.head).await?;
        let request = PrRequest {
            branch: &entry.branch,
            target: &self.config.target,
            title: &title,
            body: &body,
        };
        let pr = forge.open_or_find(&request).await.map_err(forge_stop)?;
        let said = format!("testing the merge with {}, in a batch", self.config.target);
        status(forge, &entry.head, CheckState::Pending, &said).await;
        Ok(pr)
    }

    /// Land the tested `chain`, built on `target`: the target to the
    /// chain's tip in one move. Nothing is pushed to the PRs' branches.
    pub(super) async fn land_chain(
        &self,
        forge: Option<&dyn Forge>,
        chain: &[Link],
        target: &str,
        checked: &str,
    ) -> Step<BatchOutcome> {
        let Some(last) = chain.last() else {
            return Ok(BatchOutcome::Single);
        };
        let tip = last.merged.as_str();
        self.feed.stage(
            Stage::Land,
            format!("landing the batch on {}", self.config.target),
        );
        if let Some(forge) = forge {
            if !prs_ready(forge, chain).await? {
                return Ok(BatchOutcome::Single);
            }
            self.target_unchanged(&last.entry, target).await?;
            let said = format!("{checked}; tested in a batch as {}", short_sha(tip));
            for link in chain {
                status(forge, &link.entry.head, CheckState::Success, &said).await;
                status(forge, &link.merged, CheckState::Success, &said).await;
            }
        }
        self.land(&last.entry, tip, target).await?;
        *self
            .last_green
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner) = Some(tip.to_string());
        if let Some(forge) = forge {
            for link in chain {
                self.delete_branch(&link.entry, &link.entry.head).await;
            }
            name_flaky(forge, chain, checked).await;
        }
        Ok(BatchOutcome::Landed(outcomes(chain, tip, checked)))
    }
}

/// The batch size and how many entries a run of `count` claimed entries
/// takes, asked for batches of `segment`: batches no larger than the
/// target's `batch`, and at most its `pipeline` of them.
fn sizes(count: usize, segment: usize, config: &crate::config::QueueConfig) -> (usize, usize) {
    let segment = segment.clamp(1, config.batch.max(1));
    (segment, count.min(segment * config.pipeline.max(1)))
}

/// Whether every PR of `chain` is still open at the head it was tested
/// at, read once each. One that was closed, merged or pushed to since
/// ends the batch, unlanded.
async fn prs_ready(forge: &dyn Forge, chain: &[Link]) -> Step<bool> {
    for link in chain {
        let Some(pr) = &link.pr else {
            continue;
        };
        let number = pr.pr.number;
        let now = forge.pr(number).await.map_err(forge_stop)?;
        if now.state != PrState::Open || now.head != link.entry.head {
            tracing::info!(
                entry = %link.entry.id,
                pr = number,
                state = ?now.state,
                head = %short_sha(&now.head),
                tested = %short_sha(&link.entry.head),
                "A PR changed while its batch was tested; landing nothing"
            );
            return Ok(false);
        }
    }
    Ok(true)
}

/// Name the flaky tests on every PR of the batch, as a single landing
/// does on its PR.
async fn name_flaky(forge: &dyn Forge, chain: &[Link], checked: &str) {
    if !checked.contains("flaky") {
        return;
    }
    let said = format!("The merge queue merged this with flaky tests: {checked}.");
    for pr in chain.iter().filter_map(|link| link.pr.as_ref()) {
        if let Err(error) = forge.comment(pr.pr.number, &said).await {
            tracing::warn!(%error, "Could not name the flaky tests on the PR");
        }
    }
}

/// How a batch fetch that failed with `error` stops: a `target` the
/// remote lacks fails the batch, so its first entry runs on its own,
/// which creates the target on a remote that has none yet
/// ([`super::first`]) or holds; anything else as any git error.
fn batch_fetch_failed(error: crate::error::QueueError, target: &str) -> Stop {
    if let crate::error::QueueError::Git { reason, .. } = &error {
        if super::trouble::lacks_ref(reason, &format!("refs/heads/{target}")) {
            return Stop::fail(
                crate::report::FailureKind::Other,
                format!("the remote has no branch {target}; the entries run one at a time"),
            );
        }
    }
    Stop::from(error)
}

/// What each entry of the landed `chain` records: its own link as the
/// commit it merged as, and a note naming the batch and the tested tip.
fn outcomes(chain: &[Link], tip: &str, checked: &str) -> Vec<RunOutcome> {
    let ids: Vec<&str> = chain.iter().map(|link| link.entry.id.as_str()).collect();
    let batch = format!("a batch of {} ({})", chain.len(), ids.join(", "));
    chain
        .iter()
        .map(|link| {
            let landed = match &link.pr {
                Some(pr) => format!("PR #{} merged in {batch}", pr.pr.number),
                None => format!("landed in {batch}"),
            };
            RunOutcome::Merged {
                merged: link.merged.clone(),
                note: format!(
                    "{landed}, tested together as {}; {}; {checked}",
                    short_sha(tip),
                    link.how
                ),
                pr: link.pr.as_ref().map(|pr| pr.pr.clone()),
            }
        })
        .collect()
}
