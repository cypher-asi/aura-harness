//! Why an entry next in line doesn't start, on the hub of a cloud
//! runner: the hub shows what the runner's processor found the last time
//! it looked for work, as its page brings it, and its own again once it
//! lands itself.

#![allow(clippy::unwrap_used)]

use aura_exec_merge_queue::lease::{LeaseTimes, RemoteLease};
use aura_exec_merge_queue::runner::{
    EnqueueAnswer, EnqueueRequest, RunnerApi, RunnerError, RunnerLink, RunnerPage, RunnerSpec,
};
use aura_exec_merge_queue::{
    waits, ClaimNote, ClaimState, EntryId, Integrator, Limits, MergeEntry, MergeQueue,
    MergeRequest, Origin, QueueState, QueuedPush, RepoPaths, RunOutcome,
};
use chrono::{Duration, Utc};
use std::sync::atomic::AtomicBool;
use std::sync::{Arc, Mutex};

/// A runner holding one entry, whose processor found `claims`.
struct Stuck {
    state: Mutex<QueueState>,
    claims: ClaimNote,
}

#[async_trait::async_trait]
impl RunnerApi for Stuck {
    async fn start(&self, _spec: &RunnerSpec) -> Result<RunnerPage, RunnerError> {
        self.page(0).await
    }
    async fn enqueue(&self, request: &EnqueueRequest) -> Result<EnqueueAnswer, RunnerError> {
        let mut state = self.state.lock().unwrap();
        let enqueued = state.enqueue(request.request.clone(), Utc::now());
        Ok(EnqueueAnswer::from(&enqueued))
    }
    async fn page(&self, _finished: usize) -> Result<RunnerPage, RunnerError> {
        Ok(RunnerPage {
            entries: self.state.lock().unwrap().entries.clone(),
            owner: "runner:r1".to_string(),
            claims: Some(self.claims.clone()),
            ..RunnerPage::default()
        })
    }
    async fn handoff(&self, _entries: Vec<MergeEntry>) -> Result<usize, RunnerError> {
        Ok(0)
    }
    async fn release(&self) -> Result<RunnerPage, RunnerError> {
        self.page(0).await
    }
}

struct Never;

#[async_trait::async_trait]
impl Integrator for Never {
    async fn integrate(&self, _entry: &MergeEntry) -> RunOutcome {
        std::future::pending().await
    }
}

/// The hub's queue, in `dir`, linked to `runner`.
fn link(dir: &tempfile::TempDir, hub: &MergeQueue, runner: &Arc<Stuck>) -> RunnerLink {
    let lease = Arc::new(RemoteLease::new(
        dir.path().to_path_buf(),
        "origin",
        "hub:h1",
        LeaseTimes::default(),
    ));
    RunnerLink::new(
        Arc::clone(runner) as Arc<dyn RunnerApi>,
        hub.clone(),
        lease,
        Arc::new(AtomicBool::new(false)),
    )
}

#[tokio::test]
async fn the_hub_says_why_the_runner_starts_nothing() {
    let dir = tempfile::tempdir().unwrap();
    let repo = RepoPaths::new(
        dir.path().to_path_buf(),
        dir.path().join(".git"),
        &dir.path().join("w"),
    );
    let hub = MergeQueue::open(repo, Arc::new(Never), Limits::default())
        .await
        .unwrap();
    let looked = Utc::now();
    let runner = Arc::new(Stuck {
        state: Mutex::new(QueueState::default()),
        claims: ClaimNote {
            state: ClaimState::LoginRefused,
            at: looked,
            since: looked - Duration::minutes(9),
        },
    });
    let link = link(&dir, &hub, &runner);
    let request = MergeRequest {
        push: QueuedPush {
            branch: "aura/a".to_string(),
            head: "a1".to_string(),
            remote: Some("origin".to_string()),
        },
        origin: Origin::default(),
    };
    let id = link.forward(request).await.unwrap().id().clone();
    link.sync(10).await;

    let page = hub.page(10).await;
    assert_eq!(
        page.claims.as_ref(),
        Some(&runner.claims),
        "the runner's note"
    );
    let said = waits(&page, "main", looked).remove(&id).unwrap();
    assert!(
        said.starts_with("next in line, but the queue's GitHub login is refused (since "),
        "{said}"
    );

    link.take_local();
    let page = hub.page(10).await;
    assert_eq!(page.claims, None, "the hub's own loop never looked");
    assert_eq!(
        waits(&page, "main", looked).remove(&EntryId::new(id.as_str())),
        Some("next in line".to_string())
    );
}
