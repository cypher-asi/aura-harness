//! Explicit placement changes with an in-process runner API and a local git lease.
#![allow(clippy::unwrap_used)]

use super::runner_link::hub;
use crate::support::*;
use aura_exec_merge_queue::lease::Ownership;
use aura_exec_merge_queue::runner::{
    EnqueueAnswer, EnqueueRequest, LinkState, RunnerApi, RunnerError, RunnerLink, RunnerPage,
    RunnerSpec,
};
use aura_exec_merge_queue::{Integrator, MergeEntry, QueueState};
use chrono::Utc;
use std::sync::atomic::{AtomicBool, Ordering::SeqCst};
use std::sync::Mutex;
use std::time::Duration;

#[derive(Default)]
struct Runner {
    state: Mutex<QueueState>,
    busy: AtomicBool,
    down: AtomicBool,
    released: AtomicBool,
    refuse_import: AtomicBool,
}

#[async_trait::async_trait]
impl RunnerApi for Runner {
    async fn start(&self, _: &RunnerSpec) -> Result<RunnerPage, RunnerError> {
        self.page(0).await
    }
    async fn enqueue(&self, request: &EnqueueRequest) -> Result<EnqueueAnswer, RunnerError> {
        let result = self
            .state
            .lock()
            .unwrap()
            .enqueue(request.request.clone(), Utc::now());
        Ok(EnqueueAnswer::from(&result))
    }
    async fn page(&self, _: usize) -> Result<RunnerPage, RunnerError> {
        Ok(RunnerPage {
            owner: "runner:r1".into(),
            entries: self.state.lock().unwrap().entries.clone(),
            drained: !self.busy.load(SeqCst),
            ..RunnerPage::default()
        })
    }
    async fn drain(&self, _: Duration) -> Result<bool, RunnerError> {
        if self.down.load(SeqCst) {
            return Err(RunnerError("connection refused".into()));
        }
        Ok(!self.busy.load(SeqCst))
    }
    async fn release(&self) -> Result<RunnerPage, RunnerError> {
        self.released.store(true, SeqCst);
        self.page(0).await
    }
    async fn handoff(&self, entries: Vec<MergeEntry>) -> Result<usize, RunnerError> {
        if self.refuse_import.load(SeqCst) {
            return Err(RunnerError("import refused".into()));
        }
        Ok(self
            .state
            .lock()
            .unwrap()
            .import(entries, Utc::now())
            .changed)
    }
}

#[tokio::test]
async fn busy_or_down_does_not_transfer_ownership() {
    if !has_git() {
        return;
    }
    let world = world();
    let runner = Arc::new(Runner::default());
    let hub = hub(&world, Arc::clone(&runner)).await;
    for (busy, down, reason) in [(true, false, "busy"), (false, true, "connection refused")] {
        runner.busy.store(busy, SeqCst);
        runner.down.store(down, SeqCst);
        let error = hub.link.switch_local().await.unwrap_err();
        assert!(error.contains(reason), "{error}");
        assert!(!runner.released.load(SeqCst));
        assert!(!hub.link.is_stopped());
        assert_eq!(hub.integrator.own_landing().await, Ownership::Standby);
    }
}

#[tokio::test]
async fn switch_imports_reordered_queue_and_cloud_import_precedes_lease_release() {
    if !has_git() {
        return;
    }
    let world = world();
    let runner = Arc::new(Runner::default());
    let hub = hub(&world, Arc::clone(&runner)).await;
    for (branch, file) in [("aura/a", "a.txt"), ("aura/b", "b.txt")] {
        hub.link
            .forward(agent_pushes(&world, branch, file, "content\n"))
            .await
            .unwrap();
    }
    // Both queues know the entries, but only the runner knows the new order.
    runner.state.lock().unwrap().entries.reverse();
    hub.link.switch_local().await.unwrap();
    assert!(runner.released.load(SeqCst));
    assert!(hub.link.is_stopped());
    assert_eq!(hub.integrator.own_landing().await, Ownership::Owned);
    assert!(hub.lease.holds().await);
    let entries = hub.queue.entries().await;
    let order: Vec<_> = entries
        .iter()
        .map(|e| (e.branch.as_str(), e.status))
        .collect();
    assert_eq!(
        order,
        [
            ("aura/b", MergeStatus::Queued),
            ("aura/a", MergeStatus::Queued)
        ]
    );

    return_to_cloud(&hub, &order).await;
}

async fn return_to_cloud(hub: &super::runner_link::Hub, order: &[(&str, MergeStatus)]) {
    let cloud = Arc::new(Runner::default());
    cloud.state.lock().unwrap().entries = hub.queue.entries().await.into_iter().rev().collect();
    let link = RunnerLink::new(
        Arc::clone(&cloud) as Arc<dyn RunnerApi>,
        hub.queue.clone(),
        Arc::clone(&hub.lease),
        Arc::clone(&hub.gate),
    );
    cloud.refuse_import.store(true, SeqCst);
    assert_eq!(link.sync(10).await, LinkState::HandingBack);
    assert!(hub.lease.holds().await);
    cloud.refuse_import.store(false, SeqCst);
    assert_eq!(link.sync(10).await, LinkState::Runner);
    assert!(!hub.lease.holds().await);
    assert_eq!(hub.integrator.own_landing().await, Ownership::Standby);
    let page = cloud.page(10).await.unwrap();
    assert_eq!(
        page.entries
            .iter()
            .map(|e| (e.branch.as_str(), e.status))
            .collect::<Vec<_>>(),
        order
    );
}
