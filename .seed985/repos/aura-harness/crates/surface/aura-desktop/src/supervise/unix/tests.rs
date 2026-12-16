//! The supervisor with real child processes (`sh`), short limits and a
//! home of its own: never the user's app. Each test waits for `run` to
//! return; the timeout around it is a safety net, not a wait.

use super::*;
use aura_app::app_log::supervision::SupervisorStatus;
use rustix::process::Pid;
use serde_json::Value;
use std::path::Path;

/// Limits short enough for a test; a beat that says it is stuck or
/// overdue is acted on at the first check.
fn quick() -> Limits {
    Limits {
        settle: Duration::ZERO,
        first_pause: Duration::from_millis(10),
        longest_pause: Duration::from_millis(10),
        quit_deadline: Duration::from_secs(1),
        froze_grace: Duration::from_secs(1),
        kill_wait: Duration::from_secs(5),
        poll: Duration::from_millis(20),
        check_every: Duration::from_millis(20),
        status_every: Duration::from_millis(50),
        ..Limits::default()
    }
}

/// A shell line writing a beat in `phase`, stuck `stuck_ms`, in it for
/// `phase_ms`, as this shell (`$$`, the child itself).
fn beat_line(phase: &str, stuck_ms: u64, phase_ms: u64) -> String {
    format!(
        "printf '{{\"pid\":%s,\"start_ticks\":null,\"seq\":1,\"stuck_ms\":{stuck_ms},\
         \"phase\":\"{phase}\",\"phase_ms\":{phase_ms}}}' $$ > \"$AURA_SUPERVISOR_RUN_DIR/app.json\""
    )
}

/// A supervisor in `home` running `script` with `sh`: the first run (no
/// marker yet) does `first`, every later run exits 0, a quit.
fn supervisor(home: &Path, first: &str) -> Supervisor {
    let script = format!(
        "echo run >> \"$T/runs\"; [ -e \"$T/marker\" ] && exit 0; : > \"$T/marker\"; {first}"
    );
    let spec = ChildSpec {
        program: PathBuf::from("sh"),
        args: vec!["-c".into(), script.into()],
        env: vec![("T".into(), home.as_os_str().to_owned())],
    };
    Supervisor::new(spec, Some(home.to_path_buf()), quick())
}

/// Run `supervisor` to its end.
async fn run_to_end(supervisor: &Supervisor) {
    let mut watch = Watch::exits_only();
    let child = supervisor.start().unwrap();
    let ran = tokio::time::timeout(Duration::from_secs(120), supervisor.run(child, &mut watch));
    let _exit = ran.await.expect("the supervisor ends");
}

fn runs(home: &Path) -> usize {
    std::fs::read_to_string(home.join("runs"))
        .unwrap_or_default()
        .lines()
        .count()
}

/// The supervisor journal's records, oldest first.
fn records(home: &Path) -> Vec<Value> {
    let path = &supervision::journal_paths(home)[0];
    std::fs::read_to_string(path)
        .unwrap_or_default()
        .lines()
        .filter_map(|line| serde_json::from_str(line).ok())
        .collect()
}

fn events(home: &Path) -> Vec<String> {
    records(home)
        .iter()
        .filter_map(|record| record["event"].as_str().map(String::from))
        .collect()
}

fn record<'a>(records: &'a [Value], event: &str) -> &'a Value {
    records
        .iter()
        .find(|record| record["event"] == event)
        .unwrap_or_else(|| panic!("no {event} in {records:?}"))
}

#[tokio::test]
async fn a_child_that_segfaults_is_started_again_at_once() {
    let home = tempfile::tempdir().unwrap();
    let started = Instant::now();
    run_to_end(&supervisor(home.path(), "ulimit -c 0; kill -s SEGV $$")).await;
    assert!(
        started.elapsed() < Duration::from_secs(10),
        "{:?}",
        started.elapsed()
    );
    assert_eq!(runs(home.path()), 2);
    let records = records(home.path());
    let restart = record(&records, "app_restart");
    assert_eq!(restart["signal"], 11);
    assert_eq!(restart["how"], "crashed (signal 11)");
    assert_eq!(
        events(home.path()).last().map(String::as_str),
        Some("supervisor_end")
    );
}

#[tokio::test]
async fn a_child_frozen_but_alive_is_ended_and_started_again() {
    let home = tempfile::tempdir().unwrap();
    let first = format!("{}; exec sleep 600", beat_line("running", 999_999_999, 0));
    run_to_end(&supervisor(home.path(), &first)).await;
    assert_eq!(runs(home.path()), 2);
    let records = records(home.path());
    assert_eq!(record(&records, "app_unresponsive")["phase"], "running");
    let restart = record(&records, "app_restart");
    assert_eq!(restart["how"], "froze; ended by its supervisor");
    assert_eq!(restart["signal"], 9);
}

#[tokio::test]
async fn a_quit_that_hangs_is_ended_and_never_started_again() {
    let home = tempfile::tempdir().unwrap();
    let first = format!("{}; exec sleep 600", beat_line("quitting", 0, 999_999));
    run_to_end(&supervisor(home.path(), &first)).await;
    assert_eq!(runs(home.path()), 1, "the user quit it");
    let events = events(home.path());
    assert!(
        events.contains(&"app_quit_overdue".to_string()),
        "{events:?}"
    );
    assert!(!events.contains(&"app_restart".to_string()), "{events:?}");
    let records = records(home.path());
    assert_eq!(record(&records, "supervisor_end")["why"], "the app quit");
}

#[tokio::test]
async fn a_quit_that_ends_with_a_crash_is_still_a_quit() {
    let home = tempfile::tempdir().unwrap();
    let first = format!(
        "{}; ulimit -c 0; kill -s SEGV $$",
        beat_line("quitting", 0, 0)
    );
    run_to_end(&supervisor(home.path(), &first)).await;
    assert_eq!(runs(home.path()), 1);
    assert!(!events(home.path()).contains(&"app_restart".to_string()));
}

#[tokio::test]
async fn a_watchdog_exit_that_hangs_is_ended_and_started_again() {
    let home = tempfile::tempdir().unwrap();
    let first = format!("{}; exec sleep 600", beat_line("froze", 0, 999_999));
    run_to_end(&supervisor(home.path(), &first)).await;
    assert_eq!(runs(home.path()), 2);
    let records = records(home.path());
    record(&records, "app_exit_hung");
    assert_eq!(
        record(&records, "app_restart")["how"],
        "froze and hung exiting; ended by its supervisor"
    );
}

#[tokio::test]
async fn the_supervisor_says_it_watches_and_leaves_no_run_folder_behind() {
    let home = tempfile::tempdir().unwrap();
    let watching =
        "while [ ! -s \"$AURA_SUPERVISOR_RUN_DIR/supervisor.json\" ]; do sleep 0.01; done; \
         cp \"$AURA_SUPERVISOR_RUN_DIR/supervisor.json\" \"$T/status\"; \
         readlink /proc/self/fd/0 > \"$T/stdin\" 2>/dev/null; exit 3";
    let mut supervisor = supervisor(home.path(), watching);
    supervisor.limits.max_crashes = 0;
    run_to_end(&supervisor).await;
    let status: SupervisorStatus =
        supervision::read_json(&home.path().join("status")).expect("a whole status");
    assert_eq!(status.pid, std::process::id());
    assert!(status.child_pid.is_some() && status.seq >= 1);
    let run_dir = supervisor.run_dir.clone().unwrap();
    assert!(!run_dir.exists(), "its run folder goes with it");
    assert_eq!(
        record(&records(home.path()), "app_gave_up")["why"],
        "it crashed too often"
    );
    if cfg!(target_os = "linux") {
        let stdin = std::fs::read_to_string(home.path().join("stdin")).unwrap();
        assert_eq!(stdin.trim(), "/dev/null");
    }
}

#[tokio::test]
async fn the_child_is_no_group_leader_so_it_can_leave_the_terminal() {
    let home = tempfile::tempdir().unwrap();
    let supervisor = supervisor(home.path(), "exec sleep 600");
    let mut child = supervisor.start().unwrap();
    let pid = Pid::from_child(&child);
    let group = rustix::process::getpgid(Some(pid)).unwrap();
    assert_ne!(group, pid, "a group leader can't take a session of its own");
    assert_eq!(group, rustix::process::getpgrp());
    let _ = child.kill();
    let _ = child.wait();
}

/// The app's first step under the supervisor, as a shell: `setsid`
/// (util-linux) takes a session for the child itself, as
/// [`super::super::leave_terminal`] does in the app.
#[cfg(target_os = "linux")]
#[tokio::test]
async fn the_child_takes_a_session_of_its_own_with_no_terminal() {
    if !Path::new("/usr/bin/setsid").exists() {
        return;
    }
    let home = tempfile::tempdir().unwrap();
    let supervisor = supervisor(home.path(), "exec /usr/bin/setsid sleep 600");
    let mut child = supervisor.start().unwrap();
    let pid = Pid::from_child(&child);
    let deadline = std::time::Instant::now() + Duration::from_secs(5);
    while rustix::process::getsid(Some(pid)).ok() != Some(pid) {
        assert!(
            std::time::Instant::now() < deadline,
            "no session of its own"
        );
        tokio::time::sleep(Duration::from_millis(10)).await;
    }
    assert_eq!(rustix::process::getpgid(Some(pid)).unwrap(), pid);
    let tty = std::fs::read_to_string(format!("/proc/{}/stat", pid.as_raw_nonzero()))
        .unwrap()
        .rsplit_once(") ")
        .and_then(|(_, rest)| rest.split(' ').nth(4).map(str::to_owned))
        .unwrap();
    assert_eq!(tty, "0", "no controlling terminal");
    let _ = child.kill();
    let _ = child.wait();
}
