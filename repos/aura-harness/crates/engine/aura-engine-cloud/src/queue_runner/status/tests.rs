#![allow(clippy::unwrap_used, clippy::expect_used)]

use super::*;
use crate::fake::FakeProvider;
use crate::provider::{MachineOrigin, MachineStatus, NewMachine};
use aura_exec_merge_queue::lease::{LeaseTimes, RemoteLease};
use aura_exec_merge_queue::runner::{
    EnqueueAnswer, EnqueueRequest, LinkState, RunnerApi, RunnerError, RunnerPage, RunnerSpec,
};
use aura_exec_merge_queue::{Integrator, Limits, MergeEntry, MergeQueue, RepoPaths, RunOutcome};
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::Arc;

/// A runner that hands back a page with one merged entry when stopped.
#[derive(Default)]
struct Released {
    releases: AtomicUsize,
}

#[async_trait::async_trait]
impl RunnerApi for Released {
    async fn start(&self, _spec: &RunnerSpec) -> Result<RunnerPage, RunnerError> {
        Ok(RunnerPage::default())
    }
    async fn enqueue(&self, _request: &EnqueueRequest) -> Result<EnqueueAnswer, RunnerError> {
        Err(RunnerError("stopped".to_string()))
    }
    async fn page(&self, _finished: usize) -> Result<RunnerPage, RunnerError> {
        Ok(RunnerPage::default())
    }
    async fn handoff(&self, _entries: Vec<MergeEntry>) -> Result<usize, RunnerError> {
        Ok(0)
    }
    async fn release(&self) -> Result<RunnerPage, RunnerError> {
        self.releases.fetch_add(1, Ordering::SeqCst);
        Ok(RunnerPage::default())
    }
}

struct Never;

#[async_trait::async_trait]
impl Integrator for Never {
    async fn integrate(&self, _entry: &MergeEntry) -> RunOutcome {
        std::future::pending().await
    }
}

#[tokio::test]
async fn stop_hands_the_lease_back_and_hibernates_the_machine() {
    let dir = tempfile::tempdir().unwrap();
    let repo = RepoPaths::new(
        dir.path().to_path_buf(),
        dir.path().join(".git"),
        &dir.path().join("w"),
    );
    let queue = MergeQueue::open(repo, Arc::new(Never), Limits::default())
        .await
        .unwrap();
    let gate = Arc::new(AtomicBool::new(false));
    let lease = Arc::new(
        RemoteLease::new(
            dir.path().to_path_buf(),
            "origin",
            "hub:h1",
            LeaseTimes::default(),
        )
        .with_takeover_gate(Arc::clone(&gate)),
    );
    let api = Arc::new(Released::default());
    let link = aura_exec_merge_queue::runner::RunnerLink::new(
        Arc::clone(&api) as Arc<dyn RunnerApi>,
        queue,
        lease,
        Arc::clone(&gate),
    );
    let provider = FakeProvider::new();
    provider
        .create(
            &NewMachine::named("aura-queue-ab12cd34"),
            &MachineOrigin::Fresh,
        )
        .await
        .unwrap();

    let stopped = stop(&provider, &link, "aura-queue-ab12cd34").await.unwrap();

    assert!(stopped.handback.is_none());
    assert_eq!(
        api.releases.load(Ordering::SeqCst),
        1,
        "the runner released its lease"
    );
    assert!(gate.load(Ordering::SeqCst), "the hub may take the lease");
    assert_eq!(link.sync(10).await, LinkState::Stopped);
    assert_eq!(
        provider.machine("aura-queue-ab12cd34").unwrap().status,
        MachineStatus::Hibernated
    );
}

#[test]
fn each_state_has_its_label_and_price() {
    let cost = runner_cost(MachineSize::S16x64, &PriceRates::boxd_list());
    let cases = [
        (RunnerState::Starting, "starting", cost.idle_awake),
        (RunnerState::Landing, "landing", cost.busy),
        (RunnerState::Idle, "idle", cost.idle_awake),
        (RunnerState::Hibernated, "hibernated", cost.asleep),
        (
            RunnerState::Unreachable,
            "unreachable: merges wait",
            cost.idle_awake,
        ),
        (
            RunnerState::StartFailed,
            "can't start: merges wait",
            cost.idle_awake,
        ),
        (
            RunnerState::HandingBack,
            "handing back: the hub finishes its run",
            cost.idle_awake,
        ),
        (RunnerState::Stopped, "stopped: the hub lands", cost.asleep),
    ];
    for (state, label, per_hour) in cases {
        assert_eq!(state.label(), label);
        assert!((state.per_hour(&cost) - per_hour).abs() < 1e-12, "{label}");
    }
}

#[test]
fn todays_spend_adds_up_by_state_and_starts_again_each_day() {
    let mut meter = SpendMeter::new(MachineSize::S8x32, &PriceRates::boxd_list());
    let day = chrono::DateTime::parse_from_rfc3339("2026-11-29T10:00:00Z")
        .unwrap()
        .with_timezone(&Utc);
    meter.record(RunnerState::Landing, Duration::from_secs(3600), day);
    meter.record(RunnerState::Idle, Duration::from_secs(1800), day);
    let expected = meter.cost().busy + meter.cost().idle_awake / 2.0;
    assert!((meter.today() - expected).abs() < 1e-9);
    meter.record(
        RunnerState::Idle,
        Duration::from_secs(3600),
        day + chrono::Duration::days(1),
    );
    assert!((meter.today() - meter.cost().idle_awake).abs() < 1e-9);
}
