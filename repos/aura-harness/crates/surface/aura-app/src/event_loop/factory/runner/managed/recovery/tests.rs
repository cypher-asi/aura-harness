//! A real Git transfer, an initial page refusal and later acceptance on
//! the original client. No fleet discovery or stage is available here.
use super::*;
use crate::event_loop::factory::runner::{switch, tests::hook_in};
use aura_engine_cloud::{snapshots::AuraBinary, FakeProvider};
use aura_exec_merge_queue::lease::{LeaseTimes, Ownership, RemoteLease};
use aura_exec_merge_queue::runner::{EnqueueAnswer, EnqueueRequest, RunnerSpec};
use aura_exec_merge_queue::RepoPaths;
use aura_exec_merge_queue::{
    GitIntegrator, Limits, MergeEntry, MergeQueue, QueueConfig, TargetFollower,
};
use std::sync::atomic::AtomicUsize;

const MACHINE: &str = "aura-queue-1234abcd-4321aaaa";
const ACCOUNT: &str = "test-account";

#[derive(Default)]
struct Staged(AtomicUsize);

#[async_trait::async_trait]
impl RunnerApi for Staged {
    async fn page(&self, finished: usize) -> Result<RunnerPage, RunnerError> {
        assert_eq!(finished, 0);
        if self.0.fetch_add(1, Ordering::SeqCst) == 0 {
            return Err(RunnerError("page HTTP 403 lease".into()));
        }
        Ok(RunnerPage {
            owner: format!("runner:{MACHINE}"),
            repository_id: Some(7),
            ..RunnerPage::default()
        })
    }

    async fn start(&self, _: &RunnerSpec) -> Result<RunnerPage, RunnerError> {
        panic!("must never start another runner")
    }
    async fn enqueue(&self, _: &EnqueueRequest) -> Result<EnqueueAnswer, RunnerError> {
        panic!("must never resubmit while verifying")
    }
    async fn handoff(&self, _: Vec<MergeEntry>) -> Result<usize, RunnerError> {
        panic!("must never replay handoff")
    }
    async fn release(&self) -> Result<RunnerPage, RunnerError> {
        panic!("must never release")
    }
}

struct Trial {
    hook: RunnerHook,
    job: PollJob,
    cloud: Arc<CloudHub>,
    staged: Arc<Staged>,
    _fixture: crate::event_loop::subagents::tests::Fixture,
    _dir: tempfile::TempDir,
}

fn setup(top: &std::path::Path) {
    for args in [
        vec!["init", "-q", "-b", "main"],
        vec!["init", "-q", "--bare", "lease.git"],
        vec!["config", "user.name", "Fixture"],
        vec!["config", "user.email", "fixture@example.invalid"],
        vec![
            "remote",
            "add",
            "origin",
            "https://github.com/fixture/queue.git",
        ],
    ] {
        assert!(crate::test_git::command()
            .current_dir(top)
            .args(args)
            .status()
            .unwrap()
            .success());
    }
}

fn local_hook(top: &std::path::Path) -> (RunnerHook, RepoPaths) {
    let (mut hook, repo) = hook_in(top);
    hook.lease = Arc::new(
        RemoteLease::new(
            top.to_owned(),
            "lease.git",
            "hub:fixture",
            LeaseTimes::default(),
        )
        .with_takeover_gate(Arc::clone(&hook.gate)),
    );
    (hook, repo)
}

async fn trial() -> Trial {
    let dir = tempfile::tempdir().unwrap();
    let top = dir.path().to_owned();
    setup(&top);
    switch::save_preference(&hook_in(&top).1, false)
        .await
        .unwrap();
    let (hook, repo) = local_hook(&top);
    let clone = repo.clone();
    let target = Arc::new(
        TargetFollower::new(top.clone(), move |branch| {
            GitIntegrator::new(clone.clone(), QueueConfig::unchecked(branch))
        })
        .await,
    );
    let fixture = crate::event_loop::subagents::tests::fixture("ok");
    let queue = MergeQueue::open(repo, target.clone(), Limits::default())
        .await
        .unwrap();
    let cloud = CloudHub::new(
        aura_config::CloudConfig::defaults(),
        fixture.records.clone(),
        top.join("cloud"),
        Arc::new(FakeProvider::new()),
        AuraBinary::Installed,
    )
    .unwrap();
    let job = PollJob {
        agents: fixture.hub.clone(),
        queue,
        target,
        top,
        quit: CancellationToken::new(),
    };
    Trial {
        hook,
        job,
        cloud,
        staged: Arc::default(),
        _fixture: fixture,
        _dir: dir,
    }
}

impl Trial {
    async fn fail_initial_page(&self) {
        let hook = &self.hook;
        assert_eq!(hook.lease.claim().await, Ownership::Owned);
        let local = hook.lease.peek().await.unwrap().unwrap();
        let epoch = hook.transfer(&local, MACHINE).await.unwrap();
        let repo = repo_of(&self.job).await.unwrap();
        let target = self.job.target.target();
        let attempt = Attempt {
            repo: &repo,
            target: &target,
            generation: 0,
            epoch,
        };
        let peer = Peer {
            name: MACHINE.into(),
            api: self.staged.clone(),
        };
        let peer = hook.await_verification(peer, ACCOUNT.into(), &attempt);
        let failed = hook
            .publish_staged(&self.cloud, &self.job, peer, &attempt)
            .await
            .unwrap_err();
        assert!(failed.contains("403 lease"));
        assert!(hook.awaiting_verification());
        assert!(hook.local_token().is_cancelled());
        assert!(!hook.gate.load(Ordering::SeqCst));
        assert!(hook.link.read().await.is_none());
        assert_eq!(
            switch::saved_cloud(self.job.queue.repo()).await,
            Some(false)
        );
    }

    async fn retry(&self, account: &str) -> Result<(), String> {
        self.hook
            .reconcile_page(&self.job, &self.cloud, Some(account.into()))
            .await
    }
}

#[tokio::test]
async fn first_page_refusal_recovers_the_pinned_peer_and_only_then_saves_cloud() {
    let trial = trial().await;
    trial.fail_initial_page().await;
    let before = trial.hook.lease.peek().await.unwrap();
    let mut other = before.clone().unwrap();
    assert!(trial.hook.connecting_to(&other));
    other.epoch += 1;
    assert!(!trial.hook.connecting_to(&other));
    assert!(trial.retry("another account").await.is_err());
    assert_eq!(trial.staged.0.load(Ordering::SeqCst), 1);
    trial.retry(ACCOUNT).await.unwrap();
    trial.retry(ACCOUNT).await.unwrap();
    assert_eq!(trial.staged.0.load(Ordering::SeqCst), 2);
    assert!(!trial.hook.awaiting_verification());
    assert!(!trial.hook.unresolved_transfer().await);
    assert!(trial.hook.link.read().await.is_some());
    assert!(!trial.hook.local_token().is_cancelled());
    assert!(!trial.hook.gate.load(Ordering::SeqCst));
    assert_eq!(trial.hook.lease.peek().await.unwrap(), before);
    assert_eq!(
        switch::saved_cloud(trial.job.queue.repo()).await,
        Some(true)
    );
    assert_eq!(trial.hook.line(), "Cloud runner connected.");
}

#[tokio::test]
async fn stop_cancels_retries_without_reopening_local_admission() {
    let trial = trial().await;
    trial.fail_initial_page().await;
    assert!(trial.hook.stop().await.contains("admission closed"));
    assert!(trial.retry(ACCOUNT).await.is_err());
    assert_eq!(trial.staged.0.load(Ordering::SeqCst), 1);
    assert!(!trial.hook.gate.load(Ordering::SeqCst));
    assert!(trial.hook.link.read().await.is_none());
    assert_eq!(
        switch::saved_cloud(trial.job.queue.repo()).await,
        Some(false)
    );
}

#[tokio::test]
async fn restart_follows_a_transferred_queue_without_staging_or_saving_it_early() {
    let trial = trial().await;
    trial.hook.restore_owner().await.unwrap();
    assert!(trial.hook.local_token().is_cancelled());
    trial.fail_initial_page().await;
    let (restart, repo) = local_hook(&trial.job.top);
    let before = restart.lease.peek().await.unwrap();
    assert!(restart.local_token().is_cancelled());
    restart.restore_owner().await.unwrap();
    assert!(!restart.local_token().is_cancelled());
    assert!(!restart.gate.load(Ordering::SeqCst));
    assert!(restart.link.read().await.is_none());
    assert_eq!(restart.lease.peek().await.unwrap(), before);
    assert_eq!(switch::saved_cloud(&repo).await, Some(false));
}

#[tokio::test]
async fn reconnect_uses_the_probed_page_once_and_replaces_the_failed_desktop_status() {
    let trial = trial().await;
    trial.fail_initial_page().await;
    let (restart, repo) = local_hook(&trial.job.top);
    let lease = restart.lease.peek().await.unwrap().unwrap();
    let origin = repo_of(&trial.job).await.unwrap();
    let target = trial.job.target.target();
    let mut attempt = Attempt {
        repo: &origin,
        target: &target,
        generation: 0,
        epoch: lease.epoch + 1,
    };
    let peer = Peer {
        name: MACHINE.into(),
        api: trial.staged.clone(),
    };
    restart.follow_owner();
    assert!(!restart.local_token().is_cancelled());
    assert!(!restart.gate.load(Ordering::SeqCst));
    let error = restart
        .link_verified(&trial.cloud, &trial.job, peer.clone(), &attempt)
        .await
        .unwrap_err();
    assert!(error.contains("lease changed"));
    assert!(restart.link.read().await.is_none());
    assert_eq!(switch::saved_cloud(&repo).await, Some(false));
    restart.reconnect_failed(&error);
    assert!(restart.line().contains("lease changed"));

    attempt.epoch = lease.epoch;
    let seen = restart
        .link_verified(&trial.cloud, &trial.job, peer, &attempt)
        .await
        .unwrap();
    restart.connected(&trial.job, seen).await.unwrap();
    assert_eq!(
        trial.staged.0.load(Ordering::SeqCst),
        1,
        "only the initial transfer needed page(0)"
    );
    assert_eq!(restart.line(), "Cloud runner connected.");
    assert_eq!(switch::saved_cloud(&repo).await, Some(true));
    assert_eq!(restart.lease.peek().await.unwrap(), Some(lease));
    assert!(restart.link.read().await.is_some());
    assert!(!restart.gate.load(Ordering::SeqCst));
}

#[tokio::test]
async fn desktop_runner_progress_observes_recovery_without_repeating_handoff() {
    use crate::event_loop::factory::runner::Progress;
    use aura_engine_cloud::{BootEvent, BootReporter, BootStage, StageState};

    let trial = trial().await;
    trial.fail_initial_page().await;
    let before = trial.hook.lease.peek().await.unwrap();
    let (boot, mut events) = BootReporter::channel();
    let mut progress = Progress::new(&boot);
    progress.step(BootStage::Readiness, "Confirming the cloud runner");
    let waiting = trial
        .hook
        .wait_for_attachment(&mut progress, Ok("Waiting".into()));
    let (observed, retry) = tokio::join!(biased; waiting, trial.retry(ACCOUNT));
    retry.unwrap();
    assert_eq!(
        progress.finish(observed).unwrap(),
        "Cloud runner connected."
    );
    assert_eq!(trial.staged.0.load(Ordering::SeqCst), 2);
    assert_eq!(trial.hook.lease.peek().await.unwrap(), before);
    let mut waited = false;
    let mut done = false;
    while let Ok(event) = events.try_recv() {
        match event {
            BootEvent::Waiting {
                stage: BootStage::Readiness,
                what: Some(_),
                limit: Some(_),
            } => waited = true,
            BootEvent::Stage {
                stage: BootStage::Readiness,
                state: StageState::Done { .. },
            } => done = waited,
            _ => {}
        }
    }
    assert!(done);
}

#[tokio::test]
async fn desktop_runner_timeout_leaves_the_connection_pending_and_does_not_retry() {
    use crate::event_loop::factory::runner::Progress;
    use aura_engine_cloud::{BootEvent, BootReporter, BootStage, StageState};

    let trial = trial().await;
    trial.fail_initial_page().await;
    let (boot, mut events) = BootReporter::channel();
    let mut progress = Progress::new(&boot);
    progress.step(BootStage::Readiness, "Confirming the cloud runner");
    let message = "Cloud owns the queue. Reconnecting automatically.";
    tokio::time::pause();
    let waiting = trial
        .hook
        .wait_for_attachment(&mut progress, Ok(message.into()));
    let result = tokio::time::timeout(std::time::Duration::from_secs(15), waiting)
        .await
        .expect("the console must finish even if the runner never responds");
    assert!(progress
        .finish(result)
        .unwrap_err()
        .contains("still pending"));
    assert!(trial.hook.awaiting_verification());
    assert_eq!(trial.staged.0.load(Ordering::SeqCst), 1);
    let mut skipped = false;
    while let Ok(event) = events.try_recv() {
        if let BootEvent::Stage {
            stage: BootStage::Readiness,
            state,
        } = event
        {
            match state {
                StageState::Started => {}
                StageState::Skipped(_) => skipped = true,
                _ => panic!("the runner has not confirmed ownership yet"),
            }
        }
    }
    assert!(skipped);
}
