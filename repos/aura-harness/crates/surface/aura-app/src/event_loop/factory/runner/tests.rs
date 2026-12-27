use super::*;

mod relink;
mod upgrade;

pub(super) fn hook_in(dir: &std::path::Path) -> (RunnerHook, RepoPaths) {
    let repo = RepoPaths::new(dir.to_path_buf(), dir.join(".git"), &dir.join("w"));
    let config = QueueRunnerConfig {
        enabled: true,
        ..QueueRunnerConfig::default()
    };
    let cloud = !repo.queue_dir().join(local::FILE).exists();
    (RunnerHook::new(config, &repo, None, cloud), repo)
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

/// A processor start that counts how often it ran.
fn counted() -> (
    Arc<std::sync::atomic::AtomicUsize>,
    Box<dyn FnOnce() + Send>,
) {
    let starts = Arc::new(std::sync::atomic::AtomicUsize::new(0));
    let counter = Arc::clone(&starts);
    let start = Box::new(move || {
        counter.fetch_add(1, Ordering::SeqCst);
    });
    (starts, start)
}

#[tokio::test]
async fn a_view_only_repo_starts_no_processor_until_the_user_lands_here() {
    let dir = tempfile::tempdir().unwrap();
    let (hook, _) = hook_in(dir.path());
    let (starts, start) = counted();
    hook.start_processor_when_local(start);
    assert_eq!(
        starts.load(Ordering::SeqCst),
        0,
        "the runner owns the queue"
    );

    hook.stop().await;
    assert_eq!(starts.load(Ordering::SeqCst), 1, "the user lands here");
    hook.stop().await;
    hook.open_gate();
    assert_eq!(starts.load(Ordering::SeqCst), 1, "one processor, once");
}

#[tokio::test]
async fn a_repo_saved_local_starts_its_processor_at_once() {
    let dir = tempfile::tempdir().unwrap();
    let (hook, _) = hook_in(dir.path());
    hook.stop().await;
    let (reopened, _) = hook_in(dir.path());
    let (starts, start) = counted();
    reopened.start_processor_when_local(start);
    assert_eq!(starts.load(Ordering::SeqCst), 1);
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
    assert!(
        lock(&reopened.status).is_stopped(),
        "no automatic cloud retry"
    );
}

/// Never asked to land anything.
pub(super) struct Unused;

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
async fn a_late_reconnect_cannot_replace_an_existing_link_or_undo_a_stop() {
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
    assert!(hook.may_attach(None));
    assert!(!hook.may_attach(Some(&old)));
    hook.handoff_held();
    assert!(hook.may_attach(None), "refusal must not open takeover");
    hook.stop().await;
    assert!(!hook.may_attach(None), "a stop wins");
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

#[test]
fn recovery_is_held_without_consuming_a_retry() {
    let dir = tempfile::tempdir().unwrap();
    let (hook, _) = hook_in(dir.path());
    let now = chrono::Utc::now();
    let mut facts = supervisor::Facts::of(&[], now);
    facts.queued = true;
    facts.reach = supervisor::Reach::Answers;
    facts.waiting_since = Some(now - chrono::Duration::minutes(30));
    let ladder = Ladder::default();
    assert!(hook.turnover_held(&facts, &ladder));
    assert!(!hook.ladder_path.exists());
}

#[tokio::test]
async fn restart_uses_one_placement_without_cloud_setup_or_a_second_processor() {
    let dir = tempfile::tempdir().unwrap();
    let (_, repo) = hook_in(dir.path());
    let never = || async { panic!("must not read cloud credentials") };
    assert!(!switch::initial_cloud(&repo, false, never).await);
    for cloud in [true, false, true] {
        switch::save_preference(&repo, cloud).await.unwrap();
        let selected = switch::initial_cloud(&repo, !cloud, never).await;
        assert_eq!(selected, cloud);
        let hook = RunnerHook::new(QueueRunnerConfig::default(), &repo, None, selected);
        let (calls, start) = counted();
        hook.start_processor_when_local(start);
        assert_eq!(calls.load(Ordering::SeqCst), usize::from(!cloud));
        assert_eq!(hook.local_token().is_cancelled(), !cloud);
    }
}
