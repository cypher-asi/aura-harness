//! A queue whose lease another queue holds backs off: it claims once per
//! poll, lands nothing, and says so once per holder, not once per
//! renewal of that holder's lease (the "flapping" log of 2026-12-05).

use super::super::super::tests::{open, processor, request};
use super::super::{holder_of, same_holder};
use crate::entry::{MergeEntry, MergeStatus};
use crate::integrate::Integrator;
use crate::lease::Ownership;
use crate::state::RunOutcome;
use async_trait::async_trait;
use chrono::{DateTime, Duration as Minutes, Utc};
use std::sync::atomic::{AtomicU32, Ordering};
use std::sync::Arc;
use std::time::Duration;
use tokio_util::sync::CancellationToken;

fn held_by(owner: &str, until: DateTime<Utc>) -> Ownership {
    Ownership::HeldBy {
        owner: owner.to_string(),
        until,
    }
}

#[test]
fn a_renewal_of_the_same_holder_is_not_a_new_holder() {
    let now = Utc::now();
    let first = held_by("runner:aura-queue-8ca31cee", now);
    let renewed = held_by("runner:aura-queue-8ca31cee", now + Minutes::minutes(1));
    assert!(same_holder(&first, &renewed));

    let cases = [
        held_by("runner:aura-queue-32baa0e9", now),
        Ownership::Standby,
        Ownership::Unknown("offline".to_string()),
        Ownership::Owned,
    ];
    for other in &cases {
        assert!(!same_holder(&first, other), "{other:?}");
    }
    let unknown = Ownership::Unknown("a".to_string());
    assert!(same_holder(&unknown, &Ownership::Unknown("b".to_string())));
    assert_eq!(holder_of(&first), "runner:aura-queue-8ca31cee");
}

/// Another queue holds the lease for `held_for` claims, renewing it (its
/// `until` moves) each time; then this queue gets it. Counts the claims
/// and the runs.
struct HeldElsewhere {
    held_for: u32,
    claims: AtomicU32,
    runs: AtomicU32,
}

#[async_trait]
impl Integrator for HeldElsewhere {
    async fn integrate(&self, entry: &MergeEntry) -> RunOutcome {
        self.runs.fetch_add(1, Ordering::SeqCst);
        RunOutcome::Merged {
            merged: format!("m-{}", entry.branch),
            note: "pushed".to_string(),
            pr: None,
        }
    }

    async fn own_landing(&self) -> Ownership {
        let claim = self.claims.fetch_add(1, Ordering::SeqCst);
        if claim < self.held_for {
            let until = Utc::now() + Minutes::minutes(10 + i64::from(claim));
            return held_by("runner:elsewhere", until);
        }
        Ownership::Owned
    }
}

#[tokio::test(start_paused = true)]
async fn a_queue_whose_lease_another_holds_waits_and_lands_nothing() {
    let dir = tempfile::tempdir().unwrap();
    let integrator = Arc::new(HeldElsewhere {
        held_for: 4,
        claims: AtomicU32::new(0),
        runs: AtomicU32::new(0),
    });
    let queue = open(dir.path(), Arc::clone(&integrator) as Arc<dyn Integrator>).await;
    queue.enqueue(request("a")).await.unwrap();
    let (processor, _) = processor(&queue).await;
    let cancel = CancellationToken::new();

    let waited = tokio::time::timeout(
        Duration::from_secs(3600),
        processor.wait_for_landing(&cancel),
    )
    .await;

    assert_eq!(waited, Ok(true), "it got the lease once the other let go");
    // One claim per poll: the four the other held, then its own.
    assert_eq!(integrator.claims.load(Ordering::SeqCst), 5);
    assert_eq!(integrator.runs.load(Ordering::SeqCst), 0);
    assert_eq!(queue.entries().await[0].status, MergeStatus::Queued);
}

#[tokio::test(start_paused = true)]
async fn a_lease_released_by_hand_is_claimed_at_once_not_a_poll_later() {
    let dir = tempfile::tempdir().unwrap();
    let integrator = Arc::new(HeldElsewhere {
        held_for: 1,
        claims: AtomicU32::new(0),
        runs: AtomicU32::new(0),
    });
    let queue = open(dir.path(), Arc::clone(&integrator) as Arc<dyn Integrator>).await;
    let (processor, _) = processor(&queue).await;
    let cancel = CancellationToken::new();
    // A release by hand freed the lease while the processor waited.
    queue.inner.lease_freed.notify_one();
    let started = tokio::time::Instant::now();

    assert!(processor.wait_for_landing(&cancel).await);
    assert_eq!(integrator.claims.load(Ordering::SeqCst), 2);
    assert!(
        started.elapsed() < super::super::POLL,
        "claimed after {:?}",
        started.elapsed()
    );
}

#[tokio::test(start_paused = true)]
async fn a_waiting_queue_stops_when_cancelled() {
    let dir = tempfile::tempdir().unwrap();
    let integrator = Arc::new(HeldElsewhere {
        held_for: u32::MAX,
        claims: AtomicU32::new(0),
        runs: AtomicU32::new(0),
    });
    let queue = open(dir.path(), Arc::clone(&integrator) as Arc<dyn Integrator>).await;
    let (processor, _) = processor(&queue).await;
    let cancel = CancellationToken::new();
    cancel.cancel();

    assert!(!processor.wait_for_landing(&cancel).await);
    assert_eq!(integrator.claims.load(Ordering::SeqCst), 1);
    assert_eq!(integrator.runs.load(Ordering::SeqCst), 0);
}
