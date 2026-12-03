use super::*;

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
