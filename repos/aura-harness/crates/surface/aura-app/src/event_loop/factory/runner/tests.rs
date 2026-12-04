use super::*;
use aura_exec_merge_queue::runner::{RunnerError as Refusal, RunnerPage as Page};

fn hook() -> (RunnerHook, RepoPaths) {
    let dir = std::env::temp_dir();
    let repo = RepoPaths::new(dir.clone(), dir.join(".git"), &dir.join("w"));
    let config = QueueRunnerConfig {
        enabled: true,
        ..QueueRunnerConfig::default()
    };
    (RunnerHook::new(config, &repo, None), repo)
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
    let (hook, _) = hook();
    let said = hook.stop().await;
    assert!(said.contains("merges land on this computer"), "{said}");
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

/// A runner's node that restarts it in place, or refuses as a node from
/// before `/v1/queue/restart` does; counts the restarts asked for.
struct Node {
    restarts: std::sync::atomic::AtomicU32,
    can_restart: bool,
}

#[async_trait::async_trait]
impl aura_exec_merge_queue::runner::RunnerApi for Node {
    async fn start(&self, _: &aura_exec_merge_queue::runner::RunnerSpec) -> Result<Page, Refusal> {
        Ok(Page::default())
    }
    async fn enqueue(
        &self,
        _: &aura_exec_merge_queue::runner::EnqueueRequest,
    ) -> Result<aura_exec_merge_queue::runner::EnqueueAnswer, Refusal> {
        Err(Refusal("not here".to_string()))
    }
    async fn page(&self, _: usize) -> Result<Page, Refusal> {
        Ok(Page::default())
    }
    async fn handoff(&self, _: Vec<aura_exec_merge_queue::MergeEntry>) -> Result<usize, Refusal> {
        Ok(0)
    }
    async fn release(&self) -> Result<Page, Refusal> {
        Ok(Page::default())
    }
    async fn restart(&self) -> Result<Page, Refusal> {
        self.restarts.fetch_add(1, Ordering::SeqCst);
        if self.can_restart {
            Ok(Page::default())
        } else {
            Err(Refusal("404 Not Found".to_string()))
        }
    }
}

/// `hook` linked to `node`, its queue in `dir`.
async fn link(hook: &RunnerHook, node: Arc<Node>, dir: &std::path::Path) {
    let repo = RepoPaths::new(dir.to_path_buf(), dir.join(".git"), &dir.join("w"));
    let integrator = aura_exec_merge_queue::GitIntegrator::new(
        repo.clone(),
        aura_exec_merge_queue::QueueConfig::unchecked("main"),
    );
    let queue = MergeQueue::open(repo, Arc::new(integrator), Default::default())
        .await
        .unwrap();
    let link = RunnerLink::new(node, queue, hook.lease(), Arc::clone(&hook.gate));
    *hook.link.write().await = Some(Arc::new(link.without_fallback()));
}

#[tokio::test]
async fn a_heal_restart_replaces_the_runner_on_its_node() {
    let (hook, _) = hook();
    assert!(!hook.restart_in_place().await, "no runner linked yet");
    let dir = tempfile::tempdir().unwrap();
    let node = Arc::new(Node {
        restarts: Default::default(),
        can_restart: true,
    });
    link(&hook, Arc::clone(&node), dir.path()).await;

    assert!(hook.restart_in_place().await);
    assert_eq!(node.restarts.load(Ordering::SeqCst), 1);
}

/// A heal that has just come to [`heal::Step::Restart`].
fn due_a_restart() -> heal::Heal {
    let mut heal = heal::Heal::default();
    let stuck = heal::Look {
        waiting: true,
        moved: None,
    };
    let t0 = Instant::now();
    heal.look(stuck, t0);
    assert_eq!(
        heal.look(stuck, t0 + heal::STUCK_AFTER),
        heal::Step::Restart
    );
    heal
}

#[tokio::test]
async fn a_heal_restart_that_replaces_the_runner_waits_on_it() {
    let (hook, _) = hook();
    let dir = tempfile::tempdir().unwrap();
    let node = Arc::new(Node {
        restarts: Default::default(),
        can_restart: true,
    });
    link(&hook, Arc::clone(&node), dir.path()).await;

    let mut heal = due_a_restart();
    assert_eq!(hook.restart(&mut heal).await, heal::Step::Wait);
    assert_eq!(node.restarts.load(Ordering::SeqCst), 1);
}

#[tokio::test]
async fn a_node_that_cannot_restart_in_place_has_the_queue_handed_back_at_once() {
    let (hook, _) = hook();
    let dir = tempfile::tempdir().unwrap();
    let node = Arc::new(Node {
        restarts: Default::default(),
        can_restart: false,
    });
    link(&hook, Arc::clone(&node), dir.path()).await;

    let mut heal = due_a_restart();
    assert_eq!(
        hook.restart(&mut heal).await,
        heal::Step::HandBack,
        "a start would only reconnect to the stuck runner"
    );
    assert_eq!(node.restarts.load(Ordering::SeqCst), 1);
    assert_eq!(
        heal.stuck_for(Instant::now()),
        Duration::ZERO,
        "the count starts over for when the runner is tried again"
    );
}
