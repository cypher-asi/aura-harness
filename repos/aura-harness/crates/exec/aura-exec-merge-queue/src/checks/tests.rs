#![allow(clippy::unwrap_used, clippy::expect_used)]

use super::*;

async fn check(command: &str, timeout: Duration) -> (Result<(), CheckFailure>, tempfile::TempDir) {
    let dir = tempfile::tempdir().unwrap();
    let log = dir.path().join("check.log");
    (
        run_check_on(dir.path(), command, timeout, &log, &[]).await,
        dir,
    )
}

#[tokio::test]
async fn a_passing_check_is_ok() {
    assert_eq!(check("true", Duration::from_secs(10)).await.0, Ok(()));
}

#[tokio::test]
async fn a_failing_check_says_how_it_ended_with_its_output() {
    let failure = check("echo boom; echo bang >&2; exit 3", Duration::from_secs(10))
        .await
        .0
        .unwrap_err();
    assert!(failure.reason.contains("exit 3"), "{}", failure.reason);
    assert!(failure.reason.contains("boom"), "{}", failure.reason);
    assert!(failure.reason.contains("bang"), "{}", failure.reason);
}

#[tokio::test]
async fn a_check_running_too_long_times_out() {
    let failure = check("echo waiting; sleep 5", Duration::from_millis(100))
        .await
        .0
        .unwrap_err();
    assert!(failure.timed_out);
    assert!(!failure.exited, "no verdict of its own");
    assert!(
        failure.reason.starts_with("check timed out after 100 ms"),
        "{}",
        failure.reason
    );
    assert!(failure.reason.contains("waiting"), "{}", failure.reason);
}

#[tokio::test]
async fn a_check_that_fails_in_time_did_not_time_out() {
    let failure = check("exit 1", Duration::from_secs(10))
        .await
        .0
        .unwrap_err();
    assert!(!failure.timed_out);
    assert!(failure.exited, "its own verdict");
}

#[test]
fn a_time_limit_reads_in_minutes_seconds_or_milliseconds() {
    for (limit, said) in [
        (Duration::from_secs(45 * 60), "45 min"),
        (Duration::from_secs(60 * 60), "60 min"),
        (Duration::from_secs(90), "90 s"),
        (Duration::from_secs(1), "1 s"),
        (Duration::from_millis(250), "250 ms"),
    ] {
        assert_eq!(span(limit), said);
    }
}

#[cfg(unix)]
#[tokio::test]
async fn a_timeout_kills_what_the_check_started_too() {
    let dir = tempfile::tempdir().unwrap();
    let marker = dir.path().join("still-running");
    // The shell starts a child that would write the marker later.
    let command = format!("(sleep 1; touch {}) & wait", marker.display());
    let log = dir.path().join("check.log");
    let failed = run_check_on(dir.path(), &command, Duration::from_millis(100), &log, &[]).await;
    assert!(failed.is_err());
    tokio::time::sleep(Duration::from_millis(1_500)).await;
    assert!(!marker.exists(), "the check's child outlived its timeout");
}

#[tokio::test]
async fn only_the_end_of_a_long_output_is_kept() {
    let failure = check("seq 1 200000; exit 1", Duration::from_secs(30))
        .await
        .0
        .unwrap_err();
    assert!(failure.reason.ends_with("200000"), "{}", failure.reason);
    assert!(failure.reason.len() < TAIL_CHARS + 100);
}

#[cfg(unix)]
#[tokio::test]
async fn a_check_whose_future_is_dropped_takes_its_processes_with_it() {
    let dir = tempfile::tempdir().unwrap();
    let marker = dir.path().join("still-running");
    let command = format!("(sleep 1; touch {}) & wait", marker.display());
    let log = dir.path().join("check.log");
    // Like a shutdown or the entry's time limit: the check's future is
    // dropped while it runs, its own timeout far away.
    let cut = tokio::time::timeout(
        Duration::from_millis(100),
        run_check_on(dir.path(), &command, Duration::from_secs(60), &log, &[]),
    )
    .await;
    assert!(cut.is_err(), "the check was cut off");
    tokio::time::sleep(Duration::from_millis(1_500)).await;
    assert!(
        !marker.exists(),
        "the check's child outlived its dropped future"
    );
}

#[cfg(unix)]
#[tokio::test]
async fn what_a_passing_check_left_in_the_background_is_stopped() {
    let dir = tempfile::tempdir().unwrap();
    let marker = dir.path().join("still-running");
    let command = format!("(sleep 1; touch {}) >/dev/null 2>&1 &", marker.display());
    let log = dir.path().join("check.log");
    let passed = run_check_on(dir.path(), &command, Duration::from_secs(10), &log, &[]).await;
    assert_eq!(passed, Ok(()));
    tokio::time::sleep(Duration::from_millis(1_500)).await;
    assert!(!marker.exists(), "a background child outlived its check");
}

/// What `command` sets `name` to: `Some(None)` when it removes it,
/// `None` when it leaves it as the process has it.
fn set_to(command: &Command, name: &str) -> Option<Option<String>> {
    command
        .as_std()
        .get_envs()
        .find(|(key, _)| *key == name)
        .map(|(_, value)| value.map(|v| v.to_string_lossy().into_owned()))
}

#[test]
fn the_queues_variables_come_only_from_the_queue() {
    let dir = Path::new(".");
    let unset = check_command(dir, "true", &[]);
    for name in [BASE_ENV, BATCH_ENV] {
        assert_eq!(set_to(&unset, name), Some(None), "{name} not cleared");
    }
    let env = [
        (BATCH_ENV.to_string(), "1".to_string()),
        (BASE_ENV.to_string(), "abc".to_string()),
    ];
    let set = check_command(dir, "true", &env);
    assert_eq!(set_to(&set, BATCH_ENV), Some(Some("1".to_string())));
    assert_eq!(set_to(&set, BASE_ENV), Some(Some("abc".to_string())));
}

/// The desktop supervisor's variables, as it starts the app with them.
const SUPERVISOR_ENV: [(&str, &str); 3] = [
    ("AURA_SUPERVISED", "1"),
    ("AURA_SUPERVISOR_PID", "4242"),
    ("AURA_SUPERVISOR_RUN_DIR", "/tmp/aura-supervisor"),
];

#[test]
fn a_check_started_by_a_supervised_app_does_not_see_the_supervisor() {
    // This test binary again, as the supervised app that runs the check.
    let inner = format!(
        "{}::under_a_supervisor_a_check_sees_none_of_its_variables",
        module_path!().split_once("::").unwrap().1
    );
    let output = std::process::Command::new(std::env::current_exe().unwrap())
        .args(["--exact", &inner, "--ignored", "--nocapture"])
        .envs(SUPERVISOR_ENV)
        .output()
        .unwrap();
    let stdout = String::from_utf8_lossy(&output.stdout);
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert!(output.status.success(), "{stdout}\n{stderr}");
    assert!(stdout.contains("1 passed"), "the inner test ran: {stdout}");
}

#[tokio::test]
#[ignore = "run by a_check_started_by_a_supervised_app_does_not_see_the_supervisor"]
async fn under_a_supervisor_a_check_sees_none_of_its_variables() {
    if SUPERVISOR_ENV
        .iter()
        .any(|(name, _)| std::env::var_os(name).is_none())
    {
        return;
    }
    let dir = tempfile::tempdir().unwrap();
    let log = dir.path().join("check.log");
    let seen = dir.path().join("env.txt");
    let command = format!("env > '{}'", seen.display());
    let ran = run_check_on(dir.path(), &command, Duration::from_secs(10), &log, &[]).await;
    assert_eq!(ran, Ok(()));
    let seen = std::fs::read_to_string(seen).unwrap();
    assert!(seen.contains("CI=true"), "the check's environment: {seen}");
    for (name, _) in SUPERVISOR_ENV {
        assert!(!seen.contains(name), "{name} reached the check: {seen}");
    }
}

#[test]
fn tail_keeps_the_last_lines() {
    let text: String = (0..100).map(|n| format!("line {n}\n")).collect();
    let kept = tail(&text);
    assert!(kept.starts_with("line 70"));
    assert!(kept.ends_with("line 99"));
}

/// Limits of a whole minute with `silence` as the silence limit.
fn silent_after(silence: Duration) -> CheckLimits {
    CheckLimits {
        total: Duration::from_secs(60),
        silence,
    }
}

#[tokio::test]
async fn a_check_that_prints_nothing_is_cut_off_as_timed_out() {
    let dir = tempfile::tempdir().unwrap();
    let log = dir.path().join("check.log");
    let limits = silent_after(Duration::from_millis(300));
    let started = std::time::Instant::now();
    let failure = run_check_on(dir.path(), "echo start; sleep 30", limits, &log, &[])
        .await
        .unwrap_err();
    assert!(started.elapsed() < Duration::from_secs(10), "cut off early");
    assert!(failure.timed_out, "handled as a timeout");
    assert!(!failure.exited, "no verdict of its own");
    assert!(
        failure
            .reason
            .starts_with("check printed nothing for 300 ms"),
        "{}",
        failure.reason
    );
    assert!(failure.reason.contains("start"), "{}", failure.reason);
}

#[tokio::test]
async fn a_check_that_keeps_printing_runs_past_its_silence_limit() {
    let dir = tempfile::tempdir().unwrap();
    let log = dir.path().join("check.log");
    let limits = silent_after(Duration::from_millis(500));
    // About 1.5 s in all, a line every 0.1 s.
    let command = "i=0; while [ $i -lt 15 ]; do echo $i; sleep 0.1; i=$((i+1)); done";
    let passed = run_check_on(dir.path(), command, limits, &log, &[]).await;
    assert_eq!(passed, Ok(()));
}

#[test]
fn a_bare_duration_is_the_whole_limit_with_the_default_silence() {
    let limits = CheckLimits::from(Duration::from_secs(90));
    assert_eq!(limits.total, Duration::from_secs(90));
    assert_eq!(limits.silence, DEFAULT_CHECK_SILENCE);
}

#[test]
fn the_config_file_sets_the_silence_limit_else_the_default_applies() {
    use crate::config::QueueConfig;
    let dir = tempfile::tempdir().unwrap();
    let base = QueueConfig::unchecked("main");
    let with = |text: &str| base.with_checks(Some(text), dir.path()).unwrap();
    let set = with("check_silence_secs = 600\ncheck_timeout_secs = 2400\n");
    assert_eq!(
        set.check_limits(),
        CheckLimits {
            total: Duration::from_secs(2400),
            silence: Duration::from_secs(600),
        }
    );
    assert_eq!(with("batch = 2\n").check_silence, DEFAULT_CHECK_SILENCE);
    assert_eq!(
        with("check_silence_secs = 0\n").check_silence,
        DEFAULT_CHECK_SILENCE,
        "zero would cut off every check at once"
    );
    assert_eq!(base.check_silence, DEFAULT_CHECK_SILENCE);
}

#[cfg(unix)]
#[tokio::test]
async fn a_silence_cut_off_kills_what_the_check_started_too() {
    let dir = tempfile::tempdir().unwrap();
    let marker = dir.path().join("still-running");
    let command = format!("(sleep 1; touch {}) & wait", marker.display());
    let log = dir.path().join("check.log");
    let limits = silent_after(Duration::from_millis(200));
    let failure = run_check_on(dir.path(), &command, limits, &log, &[])
        .await
        .unwrap_err();
    assert!(failure.timed_out, "{}", failure.reason);
    tokio::time::sleep(Duration::from_millis(1_500)).await;
    assert!(!marker.exists(), "the check's child outlived its cut-off");
}

/// `command` as a check under `slots`, without a jail.
async fn slotted(dir: &Path, command: &str, slots: &BuildSlots) -> Result<(), CheckFailure> {
    let log = dir.join("check.log");
    let limits = CheckLimits::from(Duration::from_secs(30));
    run_check_slotted(
        dir,
        (command, limits),
        (&log, &[]),
        (None, None),
        Some(slots),
    )
    .await
}

#[tokio::test]
async fn a_check_holds_a_build_slot_while_it_runs_and_says_so_to_what_it_starts() {
    let dir = tempfile::tempdir().unwrap();
    let slots = BuildSlots::new(dir.path().join("slots"), 1);
    let (seen, go) = (dir.path().join("seen.txt"), dir.path().join("go"));
    let command = format!(
        "echo \"$AURA_BUILD_SLOT\" > '{}'; while [ ! -e '{}' ]; do sleep 0.05; done",
        seen.display(),
        go.display()
    );
    let watching = async {
        while !seen.exists() {
            tokio::time::sleep(Duration::from_millis(20)).await;
        }
        let free = slots.try_acquire().unwrap().is_some();
        std::fs::write(&go, b"").unwrap();
        free
    };
    let (ran, free_meanwhile) = tokio::join!(slotted(dir.path(), &command, &slots), watching);
    assert_eq!(ran, Ok(()));
    assert!(!free_meanwhile, "the running check holds the only slot");
    assert_eq!(std::fs::read_to_string(seen).unwrap().trim(), "1");
    assert!(
        slots.try_acquire().unwrap().is_some(),
        "freed with the check"
    );
}

#[tokio::test]
async fn a_check_waits_for_a_build_slot_before_it_starts() {
    let dir = tempfile::tempdir().unwrap();
    let slots = BuildSlots::new(dir.path().join("slots"), 1);
    let marker = dir.path().join("started");
    let command = format!("touch '{}'", marker.display());
    let held = slots.try_acquire().unwrap().unwrap();
    let check = slotted(dir.path(), &command, &slots);
    tokio::pin!(check);
    let early = tokio::time::timeout(Duration::from_millis(200), &mut check).await;
    assert!(early.is_err(), "still waiting for the slot");
    assert!(!marker.exists(), "not started without a slot");
    drop(held);
    assert_eq!(check.await, Ok(()));
    assert!(marker.exists());
}
