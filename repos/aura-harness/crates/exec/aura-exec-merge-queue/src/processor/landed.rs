//! Settling a run the hub only mirrors once it landed without the runner
//! saying so (`docs/merge-queue-runner.md` §4, §6): a runner that pushed
//! a merge and then stopped, before it saved the entry as merged, would
//! otherwise leave it testing on the hub for good, and every entry behind
//! it waiting.
//!
//! ## Invariants
//!
//! - Only a mirrored run ([`MergeEntry::tested_by`]) is settled, and only
//!   at the head it was seen landed at.
//! - A run is settled on the call after the one that saw its head on the
//!   target, so a healthy runner's own finish, with its PR and checks,
//!   arrives first through the mirror in between.
//! - It is recorded with the commit that brought its head onto the
//!   target ([`crate::git::landing_commit`]), else the target's tip.
//! - While the target's tip stays the same, each run is checked once:
//!   a call costs one `ls-remote`, and a fetch only for a run not yet
//!   checked at that tip.

use super::{MergeQueue, QueueEvent, LANDED_CHECK};
use crate::entry::{short_sha, EntryId, MergeEntry, MergeStatus};
use crate::error::QueueError;
use chrono::Utc;

/// How a settled run's detail begins.
const LANDED_NOTE: &str = "landed on the target";

/// What the last calls found of the mirrored runs.
#[derive(Debug, Clone, Default)]
pub(super) struct LandedMemo {
    /// The target's tip the runs in `checked` were checked at
    tip: Option<String>,
    /// Each run checked at `tip`: its id, its head, and the commit that
    /// landed it when the target holds it
    checked: Vec<Checked>,
}

#[derive(Debug, Clone)]
struct Checked {
    id: EntryId,
    head: String,
    landing: Option<String>,
}

impl Checked {
    fn is(&self, entry: &MergeEntry) -> bool {
        self.id == entry.id && self.head == entry.head
    }
}

impl MergeQueue {
    /// Finish as merged each run this queue only mirrors whose head an
    /// earlier call found on the target, the runner still reporting it
    /// running; then check the others against the target's tip, for the
    /// next call. Returns the runs it finished, each announced as
    /// [`QueueEvent::Finished`].
    ///
    /// # Errors
    /// The queue can't be saved.
    pub async fn settle_landed_runs(&self) -> Result<Vec<MergeEntry>, QueueError> {
        let mirrored: Vec<MergeEntry> = self
            .entries()
            .await
            .into_iter()
            .filter(|entry| entry.status == MergeStatus::Running && entry.tested_by.is_some())
            .collect();
        let mut memo = self.landed_memo();
        memo.checked
            .retain(|checked| mirrored.iter().any(|entry| checked.is(entry)));
        if mirrored.is_empty() {
            self.keep_landed_memo(LandedMemo::default());
            return Ok(Vec::new());
        }
        let settled = self.finish_seen_landed(&memo).await?;
        let waiting: Vec<MergeEntry> = mirrored
            .into_iter()
            .filter(|entry| !settled.iter().any(|done| done.id == entry.id))
            .collect();
        self.check_against_target(&mut memo, &waiting).await;
        self.keep_landed_memo(memo);
        Ok(settled)
    }

    /// Finish every run `memo` saw landed; returns those it finished.
    async fn finish_seen_landed(&self, memo: &LandedMemo) -> Result<Vec<MergeEntry>, QueueError> {
        let landed: Vec<(EntryId, String, String)> = memo
            .checked
            .iter()
            .filter_map(|checked| {
                let landing = checked.landing.clone()?;
                Some((checked.id.clone(), checked.head.clone(), landing))
            })
            .collect();
        if landed.is_empty() {
            return Ok(Vec::new());
        }
        let settled = self
            .change(move |state| {
                let now = Utc::now();
                landed
                    .iter()
                    .filter_map(|(id, head, landing)| {
                        let note = format!(
                            "{LANDED_NOTE} as {}; the cloud runner never reported it",
                            short_sha(landing)
                        );
                        state.finish_landed_mirror(id, head, landing, note, now)
                    })
                    .collect::<Vec<_>>()
            })
            .await?;
        for entry in &settled {
            let merged = entry.merged.as_deref().map(short_sha).unwrap_or_default();
            tracing::info!(entry = %entry.id, %merged, "The cloud runner landed this run without reporting it; the hub records it merged");
        }
        if !settled.is_empty() {
            self.announce(QueueEvent::Changed);
            self.announce_finished(settled.clone());
        }
        Ok(settled)
    }

    /// Check each of `runs` not yet checked at the target's tip, and
    /// remember what was found in `memo`.
    async fn check_against_target(&self, memo: &mut LandedMemo, runs: &[MergeEntry]) {
        let integrator = &self.inner.integrator;
        let remote = runs.iter().find_map(|entry| entry.remote.as_deref());
        let Some(tip) = integrator.target_tip(remote).await else {
            return;
        };
        if memo.tip.as_deref() != Some(tip.as_str()) {
            *memo = LandedMemo {
                tip: Some(tip),
                checked: Vec::new(),
            };
        }
        for entry in runs {
            if memo.checked.iter().any(|checked| checked.is(entry)) {
                continue;
            }
            let landing = self.landing_of(entry).await;
            memo.checked.push(Checked {
                id: entry.id.clone(),
                head: entry.head.clone(),
                landing,
            });
        }
    }

    /// The commit that brought `entry`'s head onto the target, when the
    /// target holds it: the merge that took it in, else the target's tip.
    async fn landing_of(&self, entry: &MergeEntry) -> Option<String> {
        let landed = self.inner.integrator.landed(entry);
        let tip = tokio::time::timeout(LANDED_CHECK, landed).await.ok()??;
        let top = &self.inner.repo.top;
        let found = crate::git::landing_commit(top, &entry.head, &tip, crate::config::GIT_TIMEOUT);
        let landing = tokio::time::timeout(LANDED_CHECK, found)
            .await
            .ok()
            .flatten();
        Some(landing.unwrap_or(tip))
    }

    fn landed_memo(&self) -> LandedMemo {
        self.inner
            .landed
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .clone()
    }

    fn keep_landed_memo(&self, memo: LandedMemo) {
        *self
            .inner
            .landed
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner) = memo;
    }
}
