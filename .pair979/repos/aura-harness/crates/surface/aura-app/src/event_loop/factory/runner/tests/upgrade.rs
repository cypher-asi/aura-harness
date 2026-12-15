//! A runner's last mirror before an upgrade, and the hub's build
//! while it is unknown.

use super::*;

/// A runner that serves its queue as `page` says.
#[derive(Default)]
struct Paged {
    page: std::sync::Mutex<aura_exec_merge_queue::runner::RunnerPage>,
}

impl Paged {
    /// Its queue: `entry`, as `status`, while it is `drained` or not.
    fn serve(&self, status: MergeStatus, drained: bool) {
        let at = chrono::Utc::now();
        let mut entry: aura_exec_merge_queue::MergeEntry =
            serde_json::from_value(serde_json::json!({
                "id": "q1456", "branch": "aura/land-codex-889-rus723", "head": "00c70db5",
                "origin": {}, "status": "queued", "enqueued_at": at - chrono::Duration::minutes(20),
            }))
            .unwrap();
        entry.status = status;
        entry.started_at = Some(at - chrono::Duration::minutes(15));
        entry.finished_at = (status != MergeStatus::Running).then_some(at);
        *lock(&self.page) = aura_exec_merge_queue::runner::RunnerPage {
            entries: vec![entry],
            owner: "runner:aura-queue-8ca31cee".to_string(),
            drained,
            ..Default::default()
        };
    }
}

#[async_trait::async_trait]
impl aura_exec_merge_queue::runner::RunnerApi for Paged {
    async fn start(
        &self,
        _spec: &aura_exec_merge_queue::runner::RunnerSpec,
    ) -> Result<aura_exec_merge_queue::runner::RunnerPage, aura_exec_merge_queue::runner::RunnerError>
    {
        Ok(lock(&self.page).clone())
    }
    async fn enqueue(
        &self,
        _request: &aura_exec_merge_queue::runner::EnqueueRequest,
    ) -> Result<
        aura_exec_merge_queue::runner::EnqueueAnswer,
        aura_exec_merge_queue::runner::RunnerError,
    > {
        Err(aura_exec_merge_queue::runner::RunnerError(
            "not in this test".into(),
        ))
    }
    async fn page(
        &self,
        _finished: usize,
    ) -> Result<aura_exec_merge_queue::runner::RunnerPage, aura_exec_merge_queue::runner::RunnerError>
    {
        Ok(lock(&self.page).clone())
    }
    async fn handoff(
        &self,
        _entries: Vec<aura_exec_merge_queue::MergeEntry>,
    ) -> Result<usize, aura_exec_merge_queue::runner::RunnerError> {
        Err(aura_exec_merge_queue::runner::RunnerError(
            "not in this test".into(),
        ))
    }
    async fn release(
        &self,
    ) -> Result<aura_exec_merge_queue::runner::RunnerPage, aura_exec_merge_queue::runner::RunnerError>
    {
        Ok(lock(&self.page).clone())
    }
}

/// A hook in `dir`, its hub's queue, and a link from it to `api`.
async fn linked_to(
    dir: &std::path::Path,
    api: Arc<dyn aura_exec_merge_queue::runner::RunnerApi>,
) -> (RunnerHook, MergeQueue, RunnerLink) {
    let (hook, repo) = hook_in(dir);
    let queue = MergeQueue::open(
        repo,
        Arc::new(Unused),
        aura_exec_merge_queue::Limits::default(),
    )
    .await
    .unwrap();
    let link = RunnerLink::new(api, queue.clone(), hook.lease(), Arc::clone(&hook.gate));
    (hook, queue, link)
}

/// What a poll of the hub's `queue` finds of a drained runner that
/// answers on build b2, not the hub's.
async fn drained_on_another_build(queue: &MergeQueue) -> supervisor::Facts {
    let mut facts = supervisor::Facts::of(&queue.entries().await, chrono::Utc::now());
    facts.reach = supervisor::Reach::Answers;
    facts.outdated = Some("b2".to_string());
    facts.drained = true;
    facts
}

/// 2026-12-08: q1457 failed its build seconds before the runner was
/// recycled onto the hub's build, and the hub showed it testing for over
/// an hour.
#[tokio::test]
async fn a_run_that_ends_just_before_an_upgrade_is_mirrored_before_the_machine_goes_down() {
    let dir = tempfile::tempdir().unwrap();
    let runner = Arc::new(Paged::default());
    runner.serve(MergeStatus::Running, false);
    let (hook, queue, link) = linked_to(dir.path(), runner.clone()).await;
    assert_eq!(link.poll(POLL_PAGE).await.state, LinkState::Runner);
    let facts = drained_on_another_build(&queue).await;
    assert!(facts.running, "the hub shows the runner's run");

    runner.serve(MergeStatus::Failed, true);
    let mut ladder = Ladder::default();
    let (action, _) = hook.climb_mirrored(&facts, &mut ladder, Some(&link)).await;
    assert_eq!(action, Action::Upgrade);
    let entries = queue.entries().await;
    assert_eq!(entries.len(), 1);
    assert_eq!(
        entries[0].status,
        MergeStatus::Failed,
        "the hub has its end before the machine goes down"
    );
}

#[tokio::test]
async fn an_upgrade_waits_while_the_runner_cannot_be_mirrored_or_still_runs() {
    let dir = tempfile::tempdir().unwrap();
    let runner = Arc::new(Paged::default());
    runner.serve(MergeStatus::Running, false);
    let (hook, queue, link) = linked_to(dir.path(), runner.clone()).await;
    link.poll(POLL_PAGE).await;
    let facts = drained_on_another_build(&queue).await;
    let away = tempfile::tempdir().unwrap();
    let (_, _, silent) = linked_to(away.path(), Arc::new(Silent)).await;
    let mut ladder = Ladder::default();
    lock(&hook.drain).drained = true;

    let (action, _) = hook
        .climb_mirrored(&facts, &mut ladder, Some(&silent))
        .await;
    assert_eq!(action, Action::Wait, "its run's end can't be read");
    assert_eq!(ladder.upgraded_to, None, "not counted as tried");
    assert_eq!(ladder::load(&hook.ladder_path), ladder, "saved so");
    assert!(!lock(&hook.drain).drained, "asked to drain again");

    let (action, _) = hook.climb_mirrored(&facts, &mut ladder, Some(&link)).await;
    assert_eq!(action, Action::Wait, "a run under way there");
    assert_eq!(ladder.upgraded_to, None);

    runner.serve(MergeStatus::Running, true);
    let (action, _) = hook.climb_mirrored(&facts, &mut ladder, Some(&link)).await;
    assert_eq!(
        action,
        Action::Upgrade,
        "drained, its run's end was never saved: no wait brings it"
    );
    assert_eq!(ladder.upgraded_to.as_deref(), Some("b2"));
}

#[tokio::test]
async fn an_idle_runner_is_polled_soon_while_the_hubs_build_is_unknown() {
    let dir = tempfile::tempdir().unwrap();
    let (hook, queue, _) = linked_to(dir.path(), Arc::new(Silent)).await;
    let idle = idle_pause(false, &hook.config);
    assert_eq!(hook.pause(&queue).await, idle);

    hook.hub_build_now(aura_engine_cloud::hub::queue_runner::BuildNow::Unknown);
    assert_eq!(hook.pause(&queue).await, update::UNKNOWN_BUILD_POLL);
    assert!(update::UNKNOWN_BUILD_POLL < idle);
    assert_eq!(*lock(&hook.outdated), None, "nor called outdated");

    hook.hub_build_now(aura_engine_cloud::hub::queue_runner::BuildNow::Changed(
        Some("733168cda2cbae24".to_string()),
    ));
    assert_eq!(hook.pause(&queue).await, idle);
    assert_eq!(lock(&hook.outdated).as_deref(), Some("733168cda2cbae24"));
}
