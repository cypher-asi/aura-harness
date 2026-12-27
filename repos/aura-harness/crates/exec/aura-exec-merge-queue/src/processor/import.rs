//! Taking in another queue's entries at a hand-off, and mirroring the
//! queue a runner lands (`docs/merge-queue-runner.md` §4).

use super::{MergeQueue, QueueEvent};
use crate::entry::{EntryId, MergeEntry, MergeStatus};
use crate::error::QueueError;
use crate::report::{Hold, HoldKind};
use crate::state::{Imported, Naming};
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

    /// Final mirror at a switch: keep the runner's queue order, followed by
    /// pushes only the hub knows, in their original relative order.
    pub(crate) async fn import_mirror(
        &self,
        entries: Vec<MergeEntry>,
        owner: String,
    ) -> Result<(), QueueError> {
        let imported = self
            .change(move |state| {
                let order: std::collections::HashMap<_, _> = entries
                    .iter()
                    .enumerate()
                    .map(|(i, e)| ((e.branch.clone(), e.head.clone()), i))
                    .collect();
                let imported = state.mirror(entries, &owner, Utc::now());
                state.entries.sort_by_cached_key(|e| {
                    order
                        .get(&(e.branch.clone(), e.head.clone()))
                        .copied()
                        .unwrap_or(usize::MAX)
                });
                imported
            })
            .await?;
        self.announce(QueueEvent::Changed);
        self.announce_finished(imported.finished);
        Ok(())
    }

    /// Mirror the queue another process lands (the cloud runner, holding
    /// the lease as `owner`): take in its `entries` as it has them
    /// ([`crate::QueueState::mirror`]), announce each that finished there as
    /// [`QueueEvent::Finished`], and its `hold`, when new, as
    /// [`QueueEvent::Held`] for the entries it holds, so this process's
    /// notices and broken-target reports go on as if it had landed them.
    /// The runner's broken-target report replaces this queue's, none
    /// included ([`crate::QueueState::mirror_broken`]). Returns the
    /// entries this queue lacked.
    ///
    /// # Errors
    /// The queue can't be saved.
    pub async fn mirror(
        &self,
        entries: Vec<MergeEntry>,
        owner: &str,
        hold: Option<Hold>,
    ) -> Result<Vec<EntryId>, QueueError> {
        self.mirror_with_pause(entries, owner, hold, None).await
    }

    /// A follower observes the runner's manual pause in the same journal
    /// transaction. A desktop controller retains its own pause authority.
    pub(crate) async fn mirror_with_pause(
        &self,
        entries: Vec<MergeEntry>,
        owner: &str,
        hold: Option<Hold>,
        follow: Option<&Option<crate::Paused>>,
    ) -> Result<Vec<EntryId>, QueueError> {
        let follow = follow.cloned();
        let owner = owner.to_string();
        let theirs = hold.clone();
        let imported = self
            .change(move |state| {
                let mut imported = state.mirror(entries, &owner, Utc::now());
                if let Some(paused) = follow {
                    if paused != state.paused {
                        state.paused = paused;
                        imported.changed += 1;
                    }
                }
                if state.mirror_broken(theirs.as_ref()) {
                    imported.changed += 1;
                }
                imported
            })
            .await?;
        for (ours, theirs) in &imported.kept_ids {
            tracing::warn!(%ours, %theirs, "A mirrored entry keeps the hub's id: a running or finished entry has the runner's");
        }
        if imported.changed > 0 {
            self.announce(QueueEvent::Changed);
        }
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

    /// Give the entry of `branch` at `head` the id `name`, the runner's
    /// for it ([`crate::QueueState::take_name_of`]).
    ///
    /// # Errors
    /// The queue can't be saved.
    pub async fn take_name(
        &self,
        branch: &str,
        head: &str,
        name: &EntryId,
    ) -> Result<Naming, QueueError> {
        let (branch, head, name) = (branch.to_string(), head.to_string(), name.clone());
        let naming = self
            .change(move |state| state.take_name_of(&branch, &head, &name))
            .await?;
        if naming == Naming::Taken {
            self.announce(QueueEvent::Changed);
        }
        Ok(naming)
    }

    /// Move the next id past `landed`, the highest one the target's
    /// history names ([`crate::QueueState::seed_ids`]); whether it moved.
    ///
    /// # Errors
    /// The queue can't be saved.
    pub async fn seed_ids(&self, landed: u64) -> Result<bool, QueueError> {
        self.change(move |state| state.seed_ids(landed)).await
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
    /// tip, a hold that has just learned its tip being the same);
    /// remembers it either way.
    fn new_hold(&self, hold: Option<Hold>) -> Option<Hold> {
        let mut last = self
            .inner
            .mirrored_hold
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        let same = |a: &Hold, b: &Hold| {
            a.kind == b.kind
                && a.reason == b.reason
                && (a.target_tip == b.target_tip || b.target_tip.is_none())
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

/// The entries `hold` holds: those parked on a broken target's tip, those
/// a systemic hold took back, or the first waiting entry for any other
/// hold.
fn held_by(entries: &[MergeEntry], hold: &Hold) -> Vec<MergeEntry> {
    let waiting = entries
        .iter()
        .filter(|entry| entry.status == MergeStatus::Queued);
    match hold.kind {
        HoldKind::TargetBroken => waiting
            .filter(|entry| entry.parked_at.is_some() && entry.parked_at == hold.target_tip)
            .cloned()
            .collect(),
        HoldKind::Systemic => waiting
            .filter(|entry| crate::state::waits_on(entry, hold))
            .cloned()
            .collect(),
        _ => waiting.take(1).cloned().collect(),
    }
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
            .mirror(parked.clone(), "runner:r1", Some(broken("t1")))
            .await
            .unwrap();
        queue
            .mirror(parked.clone(), "runner:r1", Some(broken("t1")))
            .await
            .unwrap();
        queue
            .mirror(parked, "runner:r1", Some(broken("t2")))
            .await
            .unwrap();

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

    #[tokio::test]
    async fn the_runners_word_on_a_broken_target_replaces_the_hubs_own() {
        let dir = tempfile::tempdir().unwrap();
        let repo = RepoPaths::new(
            dir.path().to_path_buf(),
            dir.path().join(".git"),
            &dir.path().join("w"),
        );
        let queue = MergeQueue::open(repo, Arc::new(Never), Limits::default())
            .await
            .unwrap();
        // The hub found the target broken while it landed itself.
        queue
            .change(|state| state.broken = Some(broken("t0")))
            .await
            .unwrap();
        let tip = |page: crate::QueuePage| page.hold.and_then(|hold| hold.target_tip);

        queue.mirror(Vec::new(), "runner:r1", None).await.unwrap();
        assert_eq!(tip(queue.page(10).await), None, "the runner says none");

        queue
            .mirror(Vec::new(), "runner:r1", Some(broken("t1")))
            .await
            .unwrap();
        assert_eq!(tip(queue.page(10).await), Some("t1".to_string()));

        let mut trouble = broken("t2");
        trouble.kind = HoldKind::Runner;
        queue
            .mirror(Vec::new(), "runner:r1", Some(trouble))
            .await
            .unwrap();
        assert_eq!(
            tip(queue.page(10).await),
            None,
            "the runner's own trouble isn't the target's"
        );
    }
}
