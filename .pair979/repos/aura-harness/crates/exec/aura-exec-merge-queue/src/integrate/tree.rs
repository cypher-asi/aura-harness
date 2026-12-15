//! Running one round of a tree ([`crate::tree`]) with git.
//!
//! 1. Fetch the target and every entry's branch, as for a batch.
//! 2. In the queue's worktree, one after the other: each leaf's chain on
//!    the target's tip, then the root's, group by group. A group with an
//!    entry that won't join the groups before it is left out of the
//!    root's chain ([`GroupFate::Conflicted`]).
//! 3. Check them all at once: the root's tip in the worktree, with the
//!    whole diagnosis of a failing test (flaky, broken target), and each
//!    leaf's tip on a check worker of its own ([`super::pipeline`]).
//! 4. The root passed: its tip lands. It failed: the tip after each of
//!    its groups but the last is checked, all at once, and the groups
//!    before the first failing one land.
//!
//! ## Invariants
//!
//! - What lands is a checked tip built on the target's tip it lands on,
//!   in one move ([`GitIntegrator::land_chain`]).
//! - Nothing of a leaf's chain is pushed.
//! - A probe that couldn't run blames no group: the root's groups from
//!   it on wait for the next round.

use super::batch::Link;
use super::pipeline::{finish, wait_all, Checked};
use super::{GitIntegrator, Step, Stop};
use crate::batch::BatchOutcome;
use crate::config::QueueConfig;
use crate::entry::{short_sha, MergeEntry};
use crate::forge::Forge;
use crate::live::{Stage, Tone};
use crate::report::Failure;
use crate::tree::{GroupFate, LeafCheck, LeafFate, Round, RoundOutcome};

/// The root's chain: its links, and where each of its groups ends.
struct RootChain {
    links: Vec<Link>,
    /// Per group of the round: the end of its links in the chain, `None`
    /// when it was left out
    ends: Vec<Option<usize>>,
}

impl RootChain {
    /// The groups in the chain, as their place in the round and the end
    /// of their links.
    fn included(&self) -> Vec<(usize, usize)> {
        let ends = self.ends.iter().enumerate();
        ends.filter_map(|(group, end)| end.map(|end| (group, end)))
            .collect()
    }

    /// The merge commit the chain's first `end` links end with.
    fn tip(&self, end: usize) -> &str {
        end.checked_sub(1)
            .and_then(|last| self.links.get(last))
            .map_or("", |link| link.merged.as_str())
    }
}

/// What deciding the root's groups needs.
struct Settle<'a> {
    forge: Option<&'a dyn Forge>,
    root: &'a RootChain,
    target: &'a str,
    config: &'a QueueConfig,
}

impl GitIntegrator {
    /// Run `round`; says how each of its groups and chains did.
    pub(super) async fn land_round(&self, round: &Round) -> RoundOutcome {
        let entries: Vec<MergeEntry> = round.entries().cloned().collect();
        self.feed.begin(&entries);
        let outcome = match self.try_round(round, &entries).await {
            Ok(outcome) => outcome,
            Err(Stop::Hold(hold)) => RoundOutcome::held(round, *hold),
            Err(Stop::Moved) => {
                tracing::info!("The target moved under a round; its entries wait for the next");
                RoundOutcome::untested(round)
            }
            Err(Stop::Fail(failure)) => {
                tracing::info!(reason = %failure.reason, "A round could not be run; its entries wait for the next");
                RoundOutcome::untested(round)
            }
        };
        let landed = outcome
            .root
            .iter()
            .any(|fate| matches!(fate, GroupFate::Landed(_)));
        let (said, tone) = if landed {
            ("the root's groups landed", Tone::Good)
        } else {
            ("the round ended; its entries run again", Tone::Plain)
        };
        self.feed.say(said, tone);
        self.feed.end(landed);
        outcome
    }

    async fn try_round(&self, round: &Round, entries: &[MergeEntry]) -> Step<RoundOutcome> {
        let Some(first) = entries.first() else {
            return Ok(RoundOutcome::untested(round));
        };
        let target = &self.config.target;
        let said = format!("merging a round of {} with {target}", entries.len());
        self.feed.stage(Stage::Merge, said);
        let target = self.fetch_batch(entries).await?.target;
        let config = self.checks_at(&target, &self.repo.worktree()).await?;
        self.prepare_worktree(&target).await?;
        let forge = self.forge_for(first, &target).await?;
        let forge = forge.as_deref();
        let in_root = round.root.iter().map(Vec::len).sum();
        let leaves = self
            .leaf_chains(forge, &round.leaves, in_root, &target)
            .await?;
        let root = self.root_chain(forge, &round.root, &target).await?;
        let settle = Settle {
            forge,
            root: &root,
            target: &target,
            config: &config,
        };
        let (checked, leaves) = self.check_round(&settle, &leaves).await;
        let root = self.settle_root(&settle, checked).await?;
        Ok(RoundOutcome {
            root,
            leaves,
            held: None,
        })
    }

    /// Check the root's tip in the worktree and each of `leaves`' tips on
    /// a worker, all at once; the root's check is `None` when it has
    /// nothing to check.
    async fn check_round(
        &self,
        settle: &Settle<'_>,
        leaves: &[Vec<Link>],
    ) -> (Option<Step<String>>, Vec<LeafFate>) {
        let tips: Vec<&str> = leaves
            .iter()
            .filter_map(|chain| chain.last())
            .map(|link| link.merged.as_str())
            .collect();
        let root = settle.root;
        tracing::info!(root = root.links.len(), leaves = tips.len(), target = %short_sha(settle.target), "Testing a round");
        let groups = root.included().len();
        let said = format!(
            "checking the root's {groups} groups and {} leaves side by side",
            tips.len()
        );
        self.feed.say(said, Tone::Plain);
        let jobs = self
            .start_workers(&tips, settle.target, settle.config)
            .await;
        let checked = match root.links.last() {
            Some(_) => Some(self.check_batch(settle.target).await),
            None => None,
        };
        let mut results = wait_all(jobs).await.into_iter();
        let leaves = leaves
            .iter()
            .map(|chain| leaf_fate(chain, &mut results))
            .collect();
        (checked, leaves)
    }

    /// Each leaf's chain of `chains`, built on `target`; `first` is the
    /// first one's first entry's place among those fetched.
    async fn leaf_chains(
        &self,
        forge: Option<&dyn Forge>,
        chains: &[Vec<MergeEntry>],
        first: usize,
        target: &str,
    ) -> Step<Vec<Vec<Link>>> {
        let worktree = self.repo.worktree();
        let mut built = Vec::with_capacity(chains.len());
        let mut at = first;
        for entries in chains {
            self.prepare_tree(&worktree, target).await?;
            built.push(self.chain(forge, entries, at, target).await?);
            at += entries.len();
        }
        Ok(built)
    }

    /// The root's chain of `groups` on `target`, left in the worktree: a
    /// group with an entry that won't join is left out, whole.
    async fn root_chain(
        &self,
        forge: Option<&dyn Forge>,
        groups: &[Vec<MergeEntry>],
        target: &str,
    ) -> Step<RootChain> {
        let worktree = self.repo.worktree();
        self.prepare_tree(&worktree, target).await?;
        let mut root = RootChain {
            links: Vec::new(),
            ends: Vec::with_capacity(groups.len()),
        };
        let mut at = 0;
        for group in groups {
            let before = root.tip(root.links.len()).to_string();
            let joined = self.chain(forge, group, at, target).await?;
            at += group.len();
            if joined.len() == group.len() {
                root.links.extend(joined);
                root.ends.push(Some(root.links.len()));
                continue;
            }
            tracing::info!(
                group = root.ends.len(),
                "A group would not merge with the root's others; it goes back to its leaf"
            );
            let before = if before.is_empty() { target } else { &before };
            self.prepare_tree(&worktree, before).await?;
            root.ends.push(None);
        }
        Ok(root)
    }

    /// What becomes of each of the root's groups, its check having ended
    /// as `checked` (`None`: there was nothing to check).
    async fn settle_root(
        &self,
        settle: &Settle<'_>,
        checked: Option<Step<String>>,
    ) -> Step<Vec<GroupFate>> {
        let mut fates: Vec<GroupFate> = settle
            .root
            .ends
            .iter()
            .map(|end| match end {
                Some(_) => GroupFate::Waits,
                None => GroupFate::Conflicted,
            })
            .collect();
        let included = settle.root.included();
        match checked {
            None => {}
            Some(Ok(said)) => {
                self.land_groups(settle, &included, &said, &mut fates)
                    .await?;
            }
            Some(Err(Stop::Fail(failure))) => {
                self.probe_root(settle, &included, *failure, &mut fates)
                    .await?;
            }
            Some(Err(other)) => return Err(other),
        }
        Ok(fates)
    }

    /// Land the root's chain up to the end of the last of `groups`, which
    /// was checked as `said`; each group lands as its links did.
    async fn land_groups(
        &self,
        settle: &Settle<'_>,
        groups: &[(usize, usize)],
        said: &str,
        fates: &mut [GroupFate],
    ) -> Step<()> {
        let Some((_, end)) = groups.last() else {
            return Ok(());
        };
        let chain = settle.root.links.get(..*end).unwrap_or_default();
        let landed = match self
            .land_chain(settle.forge, chain, settle.target, said)
            .await
        {
            Ok(BatchOutcome::Landed(outcomes)) => outcomes,
            Ok(_) | Err(Stop::Moved) => return Ok(()),
            Err(Stop::Fail(failure)) => {
                tracing::info!(reason = %failure.reason, "The root's groups could not be landed; they wait for the next round");
                return Ok(());
            }
            Err(hold) => return Err(hold),
        };
        let mut start = 0;
        for (group, end) in groups {
            if let Some(fate) = fates.get_mut(*group) {
                *fate = GroupFate::Landed(landed.get(start..*end).unwrap_or_default().to_vec());
            }
            start = *end;
        }
        Ok(())
    }

    /// The root's check of `included` failed with `failure`: check the
    /// tip after each group but the last at once, blame the first that
    /// fails (the last when none does), and land the ones before it.
    async fn probe_root(
        &self,
        settle: &Settle<'_>,
        included: &[(usize, usize)],
        failure: Failure,
        fates: &mut [GroupFate],
    ) -> Step<()> {
        let Some(((last, _), probed)) = included.split_last() else {
            return Ok(());
        };
        let tips: Vec<&str> = probed
            .iter()
            .map(|(_, end)| settle.root.tip(*end))
            .collect();
        if !tips.is_empty() {
            let said = format!(
                "the root's check failed; checking the tip after each of its first {} groups",
                tips.len()
            );
            self.feed.say(said, Tone::Plain);
        }
        let jobs = self
            .start_workers(&tips, settle.target, settle.config)
            .await;
        let results = finish(jobs).await;
        let (mut passed, mut said, mut blame) = (0, None, None);
        for ((group, _), result) in probed.iter().zip(results) {
            match result {
                Checked::Passed(note) => {
                    passed += 1;
                    said = Some(note);
                }
                Checked::Failed(failure) => {
                    blame = Some((*group, *failure));
                    break;
                }
                Checked::Untested => break,
            }
        }
        if blame.is_none() && passed == probed.len() {
            blame = Some((*last, failure));
        }
        if let Some((group, failure)) = blame {
            if let Some(fate) = fates.get_mut(group) {
                *fate = GroupFate::Failed(failure);
            }
        }
        match (said, included.get(..passed)) {
            (Some(said), Some(landing)) => self.land_groups(settle, landing, &said, fates).await,
            _ => Ok(()),
        }
    }
}

/// How a leaf's `chain` did, its check's result the next of `results`
/// (one per chain that isn't empty, in order).
fn leaf_fate(chain: &[Link], results: &mut impl Iterator<Item = Checked>) -> LeafFate {
    let check = if chain.is_empty() {
        LeafCheck::Untested
    } else {
        match results.next() {
            Some(Checked::Passed(_)) => LeafCheck::Passed,
            Some(Checked::Failed(failure)) => LeafCheck::Failed(*failure),
            Some(Checked::Untested) | None => LeafCheck::Untested,
        }
    };
    LeafFate {
        joined: chain.len(),
        check,
    }
}
