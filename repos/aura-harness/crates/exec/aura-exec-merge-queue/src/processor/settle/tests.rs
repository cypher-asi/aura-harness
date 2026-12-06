use super::super::tests::{open, processor, request};
use crate::batch::BatchOutcome;
use crate::entry::{EntryId, MergeEntry, MergeStatus};
use crate::integrate::Integrator;
use crate::report::{Hold, HoldKind};
use crate::state::RunOutcome;
use async_trait::async_trait;
use chrono::Utc;
use std::sync::{Arc, Mutex};

/// Batches of up to four, every one landing; a branch named `landed…`
/// is on the target already. Remembers what ran alone and in batches.
#[derive(Default)]
struct OnTarget {
    alone: Mutex<Vec<String>>,
    batches: Mutex<Vec<Vec<String>>>,
    /// Every run alone runs into an unreachable forge
    holds: bool,
}

fn merged(entry: &MergeEntry) -> RunOutcome {
    RunOutcome::Merged {
        merged: format!("m-{}", entry.branch),
        note: "merged".to_string(),
        pr: None,
    }
}

fn forge_down() -> Hold {
    let now = Utc::now();
    Hold {
        reason: "GitHub can't be reached".to_string(),
        kind: HoldKind::ForgeUnavailable,
        since: now,
        retry_at: now + chrono::Duration::minutes(5),
        target_tip: None,
        tests: Vec::new(),
        excerpt: None,
        suspects: Vec::new(),
    }
}

#[async_trait]
impl Integrator for OnTarget {
    async fn integrate(&self, entry: &MergeEntry) -> RunOutcome {
        self.alone.lock().unwrap().push(entry.branch.clone());
        if self.holds {
            return RunOutcome::Held(forge_down());
        }
        merged(entry)
    }

    async fn already_landed(&self, entries: &[MergeEntry]) -> Vec<EntryId> {
        entries
            .iter()
            .filter(|entry| entry.branch.starts_with("landed"))
            .map(|entry| entry.id.clone())
            .collect()
    }

    async fn batch_limit(&self) -> usize {
        4
    }

    async fn integrate_batch(&self, entries: &[MergeEntry]) -> BatchOutcome {
        let branches = entries.iter().map(|entry| entry.branch.clone()).collect();
        self.batches.lock().unwrap().push(branches);
        BatchOutcome::Landed(entries.iter().map(merged).collect())
    }
}

async fn step(integrator: Arc<OnTarget>, branches: &[&str]) -> Vec<MergeEntry> {
    let dir = tempfile::tempdir().unwrap();
    let queue = open(dir.path(), integrator).await;
    for branch in branches {
        queue.enqueue(request(branch)).await.unwrap();
    }
    let (processor, _) = processor(&queue).await;
    processor.process_step().await.unwrap().unwrap();
    queue.entries().await
}

#[tokio::test]
async fn an_entry_on_the_target_runs_alone_and_the_others_still_batch() {
    let integrator = Arc::new(OnTarget::default());
    let entries = step(Arc::clone(&integrator), &["a", "landed-b", "c"]).await;

    assert_eq!(*integrator.alone.lock().unwrap(), ["landed-b"]);
    assert_eq!(*integrator.batches.lock().unwrap(), [["a", "c"]]);
    assert!(entries.iter().all(|e| e.status == MergeStatus::Merged));
}

#[tokio::test]
async fn one_entry_left_beside_those_on_the_target_runs_alone_too() {
    let integrator = Arc::new(OnTarget::default());
    let entries = step(Arc::clone(&integrator), &["a", "landed-b"]).await;

    assert_eq!(*integrator.alone.lock().unwrap(), ["landed-b", "a"]);
    assert!(integrator.batches.lock().unwrap().is_empty());
    assert!(entries.iter().all(|e| e.status == MergeStatus::Merged));
}

#[tokio::test]
async fn without_entries_on_the_target_the_batch_is_as_claimed() {
    let integrator = Arc::new(OnTarget::default());
    step(Arc::clone(&integrator), &["a", "b", "c"]).await;

    assert!(integrator.alone.lock().unwrap().is_empty());
    assert_eq!(*integrator.batches.lock().unwrap(), [["a", "b", "c"]]);
}

#[tokio::test]
async fn a_hold_puts_the_rest_of_the_batch_back_uncharged() {
    let integrator = Arc::new(OnTarget {
        holds: true,
        ..OnTarget::default()
    });
    let entries = step(Arc::clone(&integrator), &["landed-a", "landed-b", "c"]).await;

    assert_eq!(*integrator.alone.lock().unwrap(), ["landed-a"]);
    assert!(integrator.batches.lock().unwrap().is_empty());
    assert!(entries
        .iter()
        .all(|e| e.status == MergeStatus::Queued && e.attempts == 0));
}
