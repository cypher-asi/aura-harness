//! The runner taking in pushes itself (`docs/merge-queue-roadmap.md`
//! §2.1): every [`BRANCH_INTAKE_EVERY`] it lists the remote's `aura/*`
//! branches and queues each head it doesn't have ([`crate::scan::branches`]).
//! GitHub is the record of what was pushed, so a push reaches the queue
//! though the app that made it is closed, asleep or never told the
//! runner. The app's forward only makes it sooner, and fills in the agent
//! ([`crate::QueueState::enqueue`]).
//!
//! ## Invariants
//!
//! - It runs only while the runner holds the landing lease, as the PR
//!   scan does ([`super::scan`]), so the queue it reads for duplicates is
//!   the one that lands.
//! - A head judged once is not looked at again ([`BranchIntake`]) unless
//!   its skip said a later look may queue it; a poll with no new head
//!   reads nothing but the one `ls-remote`.
//! - Entries go in through [`crate::MergeQueue::enqueue`], idempotent on
//!   branch and head, so a push the app forwards as well is one entry.

use super::QueueRunner;
use crate::config::GIT_TIMEOUT;
use crate::entry::Origin;
use crate::processor::Limits;
use crate::scan::branches::{
    fetch_facts, judge, list_agent_branches, screen, BranchHead, Judge, Screen,
};
use crate::scan::{made_heads, ScanError, Skip, SCAN_HISTORY};
use crate::state::Enqueued;
use std::collections::{HashMap, HashSet};
use std::sync::Arc;
use std::time::Duration;

/// How often the runner lists the remote's branches while it holds the
/// lease: one `ls-remote`, cheap enough to run often.
pub const BRANCH_INTAKE_EVERY: Duration = Duration::from_secs(30);
/// Branch intake looks between two prunes of the pre-ship scratch refs.
const PRUNE_EVERY: u64 = 10;

/// The heads branch intake judged for good, by branch: a later poll that
/// lists the same head skips it without a read.
#[derive(Debug, Default)]
pub struct BranchIntake {
    judged: HashMap<String, String>,
}

impl BranchIntake {
    fn is_new(&self, found: &BranchHead) -> bool {
        self.judged.get(&found.branch) != Some(&found.head)
    }

    fn settle(&mut self, branch: &str, head: &str) {
        self.judged.insert(branch.to_string(), head.to_string());
    }

    /// Forget branches the remote no longer has, so the memory stays as
    /// small as the remote's list.
    fn keep_only(&mut self, listed: &[BranchHead]) {
        let names: HashSet<&str> = listed.iter().map(|b| b.branch.as_str()).collect();
        self.judged
            .retain(|branch, _| names.contains(branch.as_str()));
    }
}

/// What one branch intake did.
#[derive(Debug, Default)]
pub struct IntakeReport {
    /// The pushes queued, by branch, and the entry each went in as
    pub queued: Vec<(String, Enqueued)>,
    /// The heads left and why
    pub skipped: Vec<(BranchHead, Skip)>,
}

/// The owner the runner gives a push: the agent code its branch ends
/// with, as the agent's name. It has no registry of agents; the hub
/// fills the agent in when it mirrors the entry.
pub(super) fn owner_of_code(code: &str) -> Origin {
    Origin {
        agent_name: Some(code.to_ascii_uppercase()),
        ..Origin::default()
    }
}

impl QueueRunner {
    /// One look at the remote's `aura/*` branches, queueing each new head
    /// that passes; `None` when the runner doesn't hold the landing lease,
    /// so it doesn't look. `intake` remembers what was judged for good.
    ///
    /// # Errors
    /// The remote or GitHub couldn't be read, or the queue couldn't take
    /// an entry. Nothing is remembered then: the next look tries again.
    pub async fn intake_once(
        &self,
        intake: &mut BranchIntake,
    ) -> Result<Option<IntakeReport>, ScanError> {
        if !self.lease.holds().await {
            return Ok(None);
        }
        let top = self.queue.repo().top.clone();
        let listed = list_agent_branches(&top, &self.spec.remote, GIT_TIMEOUT).await?;
        intake.keep_only(&listed);
        let fresh: Vec<BranchHead> = listed.into_iter().filter(|b| intake.is_new(b)).collect();
        if fresh.is_empty() {
            return Ok(Some(IntakeReport::default()));
        }
        let target = crate::target::resolve_target(&top).await;
        let entries = self.queue.page(SCAN_HISTORY).await.entries;
        let made = made_heads(&top, fresh.iter().map(|b| b.head.as_str())).await;
        let screened = screen(
            &fresh,
            &Screen {
                entries: &entries,
                target: &target,
                owner: &|code| Some(owner_of_code(code)),
                made_by_queue: &|head| made.contains(head),
            },
        );
        let mut report = IntakeReport {
            skipped: screened.skipped,
            ..IntakeReport::default()
        };
        if !screened.queue.is_empty() {
            self.take_in(screened.queue, &target, intake, &mut report)
                .await?;
        }
        for (found, skip) in &report.skipped {
            if !skip.again {
                intake.settle(&found.branch, &found.head);
            }
        }
        Ok(Some(report))
    }

    /// Judge `candidates`, screened pushes, on what the remote says of
    /// them, and queue those that pass, into `report`.
    async fn take_in(
        &self,
        mut candidates: Vec<crate::MergeRequest>,
        target: &str,
        intake: &mut BranchIntake,
        report: &mut IntakeReport,
    ) -> Result<(), ScanError> {
        let top = &self.queue.repo().top;
        let remote = &self.spec.remote;
        for request in &mut candidates {
            request.push.remote = Some(remote.clone());
        }
        let drafts = self.draft_branches(target).await?;
        let facts = fetch_facts(top, remote, target, &candidates, GIT_TIMEOUT).await?;
        let judged = judge(
            candidates,
            &Judge {
                target,
                drafts: &drafts,
                facts: &facts,
                now: chrono::Utc::now(),
                fresh_for: Limits::default().queued_ttl,
            },
        );
        report.skipped.extend(judged.skipped);
        for request in judged.queue {
            let branch = request.push.branch.clone();
            let head = request.push.head.clone();
            let enqueued = self.queue.enqueue(request).await?;
            intake.settle(&branch, &head);
            report.queued.push((branch, enqueued));
        }
        Ok(())
    }

    /// The branches whose open PR into `target` is a draft; none without
    /// a forge.
    async fn draft_branches(&self, target: &str) -> Result<HashSet<String>, ScanError> {
        let Some(forge) = &self.forge else {
            return Ok(HashSet::new());
        };
        let pulls = forge.open_pulls(target).await?;
        Ok(pulls
            .into_iter()
            .filter(|pull| pull.draft)
            .map(|pull| pull.branch)
            .collect())
    }

    /// Look at the remote's branches every [`BRANCH_INTAKE_EVERY`] until
    /// the runner stops, and every [`PRUNE_EVERY`] looks delete the
    /// pre-ship scratch refs a ship left behind
    /// ([`super::SCRATCH_TTL`]).
    pub fn watch_pushes(self: &Arc<Self>) {
        let runner = Arc::clone(self);
        tokio::spawn(async move {
            let mut intake = BranchIntake::default();
            let mut scratch = super::preship::ScratchRefs::default();
            for look in 0_u64.. {
                if look.is_multiple_of(PRUNE_EVERY) && runner.lease.holds().await {
                    let top = runner.queue.repo().top.clone();
                    match scratch
                        .prune_verified(&top, &runner.spec.remote, runner.spec.repository_id)
                        .await
                    {
                        Ok(0) => {}
                        Ok(gone) => tracing::info!(gone, "The runner deleted stale pre-ship refs"),
                        Err(error) => {
                            tracing::debug!(%error, "The runner could not list pre-ship refs");
                        }
                    }
                }
                match runner.intake_once(&mut intake).await {
                    Ok(Some(report)) if !report.queued.is_empty() => {
                        let branches: Vec<&str> =
                            report.queued.iter().map(|(b, _)| b.as_str()).collect();
                        tracing::info!(?branches, "The runner queued pushes found on the remote");
                    }
                    Ok(_) => {}
                    Err(error) => {
                        tracing::debug!(%error, "The runner could not read the remote's branches");
                    }
                }
                tokio::select! {
                    () = runner.cancel.cancelled() => return,
                    () = tokio::time::sleep(BRANCH_INTAKE_EVERY) => {}
                }
            }
        });
    }
}
