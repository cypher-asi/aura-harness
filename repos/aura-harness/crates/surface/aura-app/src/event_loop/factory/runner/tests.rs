use super::*;

fn hook_in(dir: &std::path::Path) -> (RunnerHook, RepoPaths) {
    let repo = RepoPaths::new(dir.to_path_buf(), dir.join(".git"), &dir.join("w"));
    let config = QueueRunnerConfig {
        enabled: true,
        ..QueueRunnerConfig::default()
    };
    (RunnerHook::new(config, &repo, None), repo)
}

fn hook() -> (RunnerHook, RepoPaths) {
    hook_in(&std::env::temp_dir())
}

#[test]
fn an_idle_runner_is_polled_less_often_than_it_takes_to_fall_asleep() {
    let config = QueueRunnerConfig {
        enabled: true,
        ..QueueRunnerConfig::default()
    };
    assert_eq!(idle_pause(true, &config), BUSY_POLL);
    assert!(idle_pause(false, &config) > Duration::from_secs(config.idle_secs));
    let awake = QueueRunnerConfig {
        idle: RunnerIdle::Awake,
        ..config
    };
    assert_eq!(idle_pause(false, &awake), Duration::from_secs(60));
}

#[test]
fn merges_wait_for_the_runner_from_the_start() {
    let (hook, repo) = hook();
    assert!(
        !hook.gate.load(Ordering::SeqCst),
        "this computer lands nothing while the runner is on"
    );
    assert_eq!(hook.lease.owner(), hub_owner(&repo));
}

#[tokio::test]
async fn a_stop_before_the_runner_started_lets_the_hub_land() {
    let dir = tempfile::tempdir().unwrap();
    let (hook, _) = hook_in(dir.path());
    let said = hook.stop().await;
    assert!(said.contains("run on this computer"), "{said}");
    assert!(hook.gate.load(Ordering::SeqCst));
    assert!(hook.line().contains("stopped"));
}

#[tokio::test]
async fn the_queue_tab_hears_of_a_change_of_its_line_only() {
    let (hook, _) = hook();
    let heard = || tokio::time::timeout(Duration::from_millis(50), hook.changed());
    hook.show(|shown| shown.observe(status::state_of(None, true, false)));
    assert!(heard().await.is_err(), "still starting: nothing to tell");
    hook.show(status::Shown::start_failed);
    assert!(heard().await.is_ok());
    assert!(hook.line().contains("can't start"));
}

#[test]
fn a_runner_in_trouble_is_recycled_its_ladder_saved_and_the_queue_tab_told() {
    let dir = tempfile::tempdir().unwrap();
    let (hook, _) = hook_in(dir.path());
    let now = chrono::Utc::now();
    let mut facts = supervisor::Facts::of(&[], now);
    facts.queued = true;
    facts.reach = supervisor::Reach::Answers;
    facts.waiting_since = Some(now - chrono::Duration::minutes(30));
    let mut ladder = Ladder::default();

    let action = hook.climb(&facts, &mut ladder);
    assert!(
        matches!(action, Action::Recycle { attempt: 1, .. }),
        "{action:?}"
    );
    assert_eq!(
        ladder::load(&hook.ladder_path),
        ladder,
        "saved for the next start"
    );
    assert!(
        hook.line().contains("Starting it afresh (try 1 of 2)"),
        "{}",
        hook.line()
    );

    let mut moving = supervisor::Facts::of(&[], now);
    moving.reach = supervisor::Reach::Answers;
    assert!(matches!(hook.climb(&moving, &mut ladder), Action::Wait));
    assert!(!hook.line().contains("afresh"), "{}", hook.line());
}

#[test]
fn a_runner_the_hub_rebuilt_past_after_its_link_is_upgraded_between_entries() {
    let (hook, _) = hook();
    let now = chrono::Utc::now();
    let facts = |queued: bool, running: bool| {
        let mut facts = supervisor::Facts::of(&[], now);
        facts.reach = supervisor::Reach::Answers;
        (facts.queued, facts.running) = (queued, running);
        facts.outdated = lock(&hook.outdated).clone();
        facts
    };
    assert_eq!(
        supervisor::decide(&facts(false, false), &mut Ladder::default()),
        Action::Wait,
        "linked on the hub's build"
    );

    hook.hub_rebuilt(None);
    assert_eq!(
        *lock(&hook.outdated),
        None,
        "the hub's build is the one it linked with"
    );
    hook.hub_rebuilt(Some("b545e3d310b7".to_string()));

    assert_eq!(lock(&hook.outdated).as_deref(), Some("b545e3d310b7"));
    let idle = supervisor::decide(&facts(false, false), &mut Ladder::default());
    assert_eq!(idle, Action::Upgrade);
    let busy = supervisor::decide(&facts(true, true), &mut Ladder::default());
    assert_eq!(busy, Action::Drain);
}

/// Puts every build back, noting what it was asked.
#[derive(Default)]
struct PutsBack(std::sync::Mutex<Vec<(String, String, Option<String>)>>);

#[async_trait::async_trait]
impl rollback::BuildRollback for PutsBack {
    async fn roll_back(
        &self,
        machine: &str,
        rejected: &str,
        previous: Option<&str>,
    ) -> Result<(), String> {
        let asked = (
            machine.into(),
            rejected.into(),
            previous.map(str::to_string),
        );
        lock(&self.0).push(asked);
        Ok(())
    }
}

/// A hook in `dir` whose runner came up on `aura-queue-zpay`.
fn started_hook(dir: &std::path::Path) -> RunnerHook {
    let (hook, _) = hook_in(dir);
    let rates = aura_core_types::PriceRates::default();
    hook.show(|shown| {
        shown.started(
            "aura-queue-zpay".to_string(),
            aura_config::MachineSize::default(),
            &rates,
        );
    });
    hook
}

#[tokio::test]
async fn a_build_that_failed_probation_is_put_back_and_said_until_the_hubs_build_changes() {
    let dir = tempfile::tempdir().unwrap();
    let mut hook = started_hook(dir.path());
    let fake = Arc::new(PutsBack::default());
    hook.rollback = Arc::clone(&fake) as Arc<dyn rollback::BuildRollback>;
    let why = "it landed nothing while 3 runs in a row stalled";
    assert!(
        hook.reject_build("b545e3d310b7", Some("37271e947176"), why)
            .await
    );
    let asked = lock(&fake.0).clone();
    let expected = ("aura-queue-zpay", "b545e3d310b7", Some("37271e947176"));
    assert_eq!(asked.len(), 1);
    let (machine, rejected, previous) = &asked[0];
    assert_eq!(
        (machine.as_str(), rejected.as_str(), previous.as_deref()),
        expected
    );
    let line = hook.line();
    assert!(line.contains("b545e3d310b7 was rejected"), "{line}");
    assert!(line.contains("back on 37271e947176"), "{line}");

    let rejected = probation::Rejected {
        build: "b545e3d310b7".to_string(),
        previous: Some("37271e947176".to_string()),
        why: why.to_string(),
    };
    let facts = supervisor::Facts::of(&[], chrono::Utc::now());
    let mut ladder = Ladder {
        rejected: Some(rejected),
        ..Ladder::default()
    };
    hook.climb(&facts, &mut ladder);
    assert!(hook.line().contains("was rejected"), "said while it lasts");
    ladder.rejected = None;
    hook.climb(&facts, &mut ladder);
    assert!(!hook.line().contains("rejected"), "{}", hook.line());
}

#[tokio::test]
async fn a_rejected_build_the_hub_cant_put_back_is_still_reported_and_kept() {
    let dir = tempfile::tempdir().unwrap();
    let hook = started_hook(dir.path());
    assert!(
        !hook
            .reject_build("b545e3d310b7", Some("37271e947176"), "stalls")
            .await,
        "the cloud hub has no way back yet"
    );
    let line = hook.line();
    assert!(line.contains("can't be put back"), "{line}");
    assert!(line.contains("it keeps b545e3d310b7"), "{line}");
    let says = lock(&hook.status).says();
    assert!(
        says.error.is_some_and(|error| error.contains("rejected")),
        "MEMBERS says so in red"
    );
}

#[tokio::test]
async fn user_local_handback_survives_restart_without_opening_a_cloud_link() {
    let dir = tempfile::tempdir().unwrap();
    let (hook, _) = hook_in(dir.path());
    hook.stop().await;
    assert!(hook.local_token().is_cancelled());
    let (reopened, _) = hook_in(dir.path());
    assert!(reopened.gate.load(Ordering::SeqCst));
    assert!(reopened.local_token().is_cancelled());
    assert!(lock(&reopened.status).is_stopped());
    assert!(
        !lock(&reopened.status).stopped_by_app(),
        "no automatic cloud retry"
    );
}

/// Never asked to land anything.
struct Unused;

#[async_trait::async_trait]
impl aura_exec_merge_queue::Integrator for Unused {
    async fn integrate(
        &self,
        _entry: &aura_exec_merge_queue::MergeEntry,
    ) -> aura_exec_merge_queue::RunOutcome {
        aura_exec_merge_queue::RunOutcome::Failed("not in this test".into())
    }
}

/// A runner that never answers.
struct Silent;

#[async_trait::async_trait]
impl aura_exec_merge_queue::runner::RunnerApi for Silent {
    async fn start(
        &self,
        _spec: &aura_exec_merge_queue::runner::RunnerSpec,
    ) -> Result<aura_exec_merge_queue::runner::RunnerPage, aura_exec_merge_queue::runner::RunnerError>
    {
        Err(aura_exec_merge_queue::runner::RunnerError("silent".into()))
    }
    async fn enqueue(
        &self,
        _request: &aura_exec_merge_queue::runner::EnqueueRequest,
    ) -> Result<
        aura_exec_merge_queue::runner::EnqueueAnswer,
        aura_exec_merge_queue::runner::RunnerError,
    > {
        Err(aura_exec_merge_queue::runner::RunnerError("silent".into()))
    }
    async fn page(
        &self,
        _finished: usize,
    ) -> Result<aura_exec_merge_queue::runner::RunnerPage, aura_exec_merge_queue::runner::RunnerError>
    {
        Err(aura_exec_merge_queue::runner::RunnerError("silent".into()))
    }
    async fn handoff(
        &self,
        _entries: Vec<aura_exec_merge_queue::MergeEntry>,
    ) -> Result<usize, aura_exec_merge_queue::runner::RunnerError> {
        Err(aura_exec_merge_queue::runner::RunnerError("silent".into()))
    }
    async fn release(
        &self,
    ) -> Result<aura_exec_merge_queue::runner::RunnerPage, aura_exec_merge_queue::runner::RunnerError>
    {
        Err(aura_exec_merge_queue::runner::RunnerError("silent".into()))
    }
}

#[tokio::test]
async fn a_recycle_that_never_put_the_machine_to_sleep_keeps_following_the_runner() {
    let dir = tempfile::tempdir().unwrap();
    let (hook, repo) = hook_in(dir.path());
    let queue = MergeQueue::open(
        repo,
        Arc::new(Unused),
        aura_exec_merge_queue::Limits::default(),
    )
    .await
    .unwrap();
    let old = Arc::new(RunnerLink::new(
        Arc::new(Silent),
        queue,
        hook.lease(),
        Arc::clone(&hook.gate),
    ));
    let linked = |hook: &RunnerHook| {
        let slot = hook.link.try_read().unwrap();
        slot.as_ref().is_some_and(|link| Arc::ptr_eq(link, &old))
    };

    hook.relink_awake(Some(Arc::clone(&old)), false).await;
    assert!(
        !linked(&hook),
        "asleep: nothing is sent to a sleeping machine"
    );
    hook.relink_awake(Some(Arc::clone(&old)), true).await;
    assert!(linked(&hook), "it never slept: the hub reads it again");

    hook.stop().await;
    hook.relink_awake(Some(Arc::clone(&old)), true).await;
    assert!(!linked(&hook), "a stop wins");
}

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

#[tokio::test]
async fn an_explicit_choice_is_saved_and_the_local_marker_wins() {
    let dir = tempfile::tempdir().unwrap();
    let (_, repo) = hook_in(dir.path());
    assert_eq!(
        switch::saved_cloud(&repo).await,
        None,
        "the settings decide"
    );
    switch::save_preference(&repo, true).await.unwrap();
    assert_eq!(switch::saved_cloud(&repo).await, Some(true));
    let (reopened, _) = hook_in(dir.path());
    assert!(
        !reopened.local_token().is_cancelled(),
        "cloud survives restart"
    );
    switch::save_preference(&repo, false).await.unwrap();
    assert_eq!(switch::saved_cloud(&repo).await, Some(false));
    let (reopened, _) = hook_in(dir.path());
    assert!(
        reopened.local_token().is_cancelled(),
        "local survives restart"
    );
    // The HOST tab's Stop writes only the local marker; it wins over a
    // cloud choice saved earlier.
    switch::save_preference(&repo, true).await.unwrap();
    reopened.stop().await;
    assert_eq!(switch::saved_cloud(&repo).await, Some(false));
}
