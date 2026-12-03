//! Taking in another queue's entries at a hand-off, and mirroring the
//! queue a runner lands (`docs/merge-queue-runner.md` §4).

use super::page::MirroredRuns;
use super::{MergeQueue, QueueEvent};
use crate::entry::{EntryId, MergeEntry, MergeStatus};
use crate::error::QueueError;
use crate::report::{Hold, HoldKind};
use crate::state::Imported;
use chrono::Utc;

impl MergeQueue {
    /// Take in `entries` from another queue of the same repo
    /// ([`crate::QueueState::import`]) and wake the processor; returns how
    /// many changed.
    ///
    /// # Errors
    /// The queue can't be saved.
    pub async fn import(&self, entries: Vec<MergeEntry>) -> Result<usize, QueueError> {
        let imported = self.take_in(entries).await?;
        if imported.changed > 0 {
            self.inner.wake.notify_one();
        }
        Ok(imported.changed)
    }

    /// Mirror the queue another process lands (the cloud runner): take in
    /// its `entries`, announce each that finished there as
    /// [`QueueEvent::Finished`], and its `hold`, when new, as
    /// [`QueueEvent::Held`] for the entries it holds, so this process's
    /// notices and broken-target reports go on as if it had landed them.
    /// Its running entries are kept apart, not saved: [`Self::page`]
    /// shows them running, with their step, and a change of what runs or
    /// of its step is announced as [`QueueEvent::Changed`]. Returns the
    /// entries this queue lacked.
    ///
    /// # Errors
    /// The queue can't be saved.
    pub async fn mirror(
        &self,
        entries: Vec<MergeEntry>,
        hold: Option<Hold>,
    ) -> Result<Vec<EntryId>, QueueError> {
        let running: Vec<MergeEntry> = entries
            .iter()
            .filter(|entry| entry.status == MergeStatus::Running)
            .cloned()
            .collect();
        self.mirror_runs(running);
        let imported = self.take_in(entries).await?;
        self.announce_finished(imported.finished);
        if let Some(hold) = self.new_hold(hold) {
            for entry in held_by(&self.entries().await, &hold) {
                self.announce(QueueEvent::Held {
                    entry: Box::new(entry),
                    hold: hold.clone(),
                });
            }
        }
        Ok(imported.added)
    }

    /// Stop showing what the mirrored queue runs (its runner stopped):
    /// the entries show as this queue's file has them.
    pub fn forget_mirrored_runs(&self) {
        let forgotten = std::mem::take(&mut *self.mirrored_runs());
        if !forgotten.entries.is_empty() {
            self.announce(QueueEvent::Changed);
        }
    }

    /// Keep `running`, what the mirrored queue runs now; announce it when
    /// what it shows changed.
    fn mirror_runs(&self, running: Vec<MergeEntry>) {
        let fresh = MirroredRuns {
            at: Some(Utc::now()),
            entries: running,
        };
        let changed = {
            let mut runs = self.mirrored_runs();
            let changed = runs.shown() != fresh.shown();
            *runs = fresh;
            changed
        };
        if changed {
            self.announce(QueueEvent::Changed);
        }
    }

    async fn take_in(&self, entries: Vec<MergeEntry>) -> Result<Imported, QueueError> {
        let imported = self
            .change(move |state| state.import(entries, Utc::now()))
            .await?;
        if imported.changed > 0 {
            self.announce(QueueEvent::Changed);
        }
        Ok(imported)
    }

    /// `hold` when it is not the one mirrored last (by kind, reason and
    /// tip); remembers it either way.
    fn new_hold(&self, hold: Option<Hold>) -> Option<Hold> {
        let mut last = self
            .inner
            .mirrored_hold
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        let same = |a: &Hold, b: &Hold| {
            a.kind == b.kind && a.reason == b.reason && a.target_tip == b.target_tip
        };
        let fresh = match (&hold, last.as_ref()) {
            (Some(new), Some(old)) => !same(new, old),
            (Some(_), None) => true,
            (None, _) => false,
        };
        last.clone_from(&hold);
        hold.filter(|_| fresh)
    }
}

/// The entries `hold` holds: those parked on a broken target's tip, or
/// the first waiting entry for any other hold.
fn held_by(entries: &[MergeEntry], hold: &Hold) -> Vec<MergeEntry> {
    let waiting = entries
        .iter()
        .filter(|entry| entry.status == MergeStatus::Queued);
    if hold.kind == HoldKind::TargetBroken {
        return waiting
            .filter(|entry| entry.parked_at.is_some() && entry.parked_at == hold.target_tip)
            .cloned()
            .collect();
    }
    waiting.take(1).cloned().collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::entry::{MergeRequest, Origin, QueuedPush};
    use crate::integrate::{Integrator, RepoPaths};
    use crate::processor::Limits;
    use crate::state::RunOutcome;
    use std::sync::Arc;

    struct Never;

    #[async_trait::async_trait]
    impl Integrator for Never {
        async fn integrate(&self, _entry: &MergeEntry) -> RunOutcome {
            std::future::pending().await
        }
    }

    fn broken(tip: &str) -> Hold {
        let now = Utc::now();
        Hold {
            reason: format!("main at {tip} fails x::y on its own"),
            kind: HoldKind::TargetBroken,
            since: now,
            retry_at: now,
            target_tip: Some(tip.to_string()),
            tests: vec!["x::y".to_string()],
            excerpt: None,
            suspects: Vec::new(),
        }
    }

    #[tokio::test]
    async fn a_mirrored_broken_target_is_announced_once_for_the_entries_it_parks() {
        let dir = tempfile::tempdir().unwrap();
        let repo = RepoPaths::new(
            dir.path().to_path_buf(),
            dir.path().join(".git"),
            &dir.path().join("w"),
        );
        let queue = MergeQueue::open(repo, Arc::new(Never), Limits::default())
            .await
            .unwrap();
        let request = MergeRequest {
            push: QueuedPush {
                branch: "aura/a".to_string(),
                head: "h1".to_string(),
                remote: Some("origin".to_string()),
            },
            origin: Origin::default(),
        };
        queue.enqueue(request).await.unwrap();
        let mut parked = queue.entries().await;
        parked[0].parked_at = Some("t1".to_string());
        parked[0].updated_at = Some(Utc::now() + chrono::Duration::seconds(1));
        let mut events = queue.subscribe();

        queue
            .mirror(parked.clone(), Some(broken("t1")))
            .await
            .unwrap();
        queue
            .mirror(parked.clone(), Some(broken("t1")))
            .await
            .unwrap();
        queue.mirror(parked, Some(broken("t2"))).await.unwrap();

        let held: Vec<Option<String>> = std::iter::from_fn(|| events.try_recv().ok())
            .filter_map(|event| match event {
                QueueEvent::Held { hold, .. } => Some(hold.target_tip),
                _ => None,
            })
            .collect();
        assert_eq!(
            held,
            [Some("t1".to_string())],
            "once per tip, for the entries it parks"
        );
    }
}
