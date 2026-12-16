use super::*;
use std::process::{Child, Command};

const S: fn(u64) -> Duration = Duration::from_secs;

fn beat(pid: u32, start_ticks: Option<u64>, phase: Phase, phase_s: u64) -> AppBeat {
    AppBeat {
        pid,
        start_ticks,
        seq: 1,
        stuck_ms: 0,
        phase,
        phase_ms: phase_s * 1000,
    }
}

fn seen(supervisor_alive: bool, beat: &AppBeat, silent: u64, watched: u64) -> Predecessor<'_> {
    Predecessor {
        supervisor_alive,
        app_alive: true,
        beat: Some(beat),
        silent: S(silent),
        watched: S(watched),
    }
}

#[test]
fn an_ending_app_is_waited_for_and_an_orphan_past_its_deadline_is_ended() {
    let pace = Pace::default();
    let quitting = beat(7, None, Phase::Quitting, 20);
    assert_eq!(verdict(&seen(false, &quitting, 0, 0), &pace), Verdict::Wait);
    assert_eq!(
        verdict(&seen(true, &quitting, 60, 60), &pace),
        Verdict::Wait,
        "its own supervisor ends it"
    );
    assert!(matches!(
        verdict(&seen(false, &quitting, 20, 20), &pace),
        Verdict::Kill(_)
    ));
    let froze = beat(7, None, Phase::Froze, 30);
    assert!(matches!(
        verdict(&seen(false, &froze, 0, 0), &pace),
        Verdict::Kill(_)
    ));
}

#[test]
fn a_healthy_app_is_left_and_a_silent_orphan_is_ended() {
    let pace = Pace::default();
    let running = beat(7, None, Phase::Running, 600);
    assert_eq!(
        verdict(&seen(true, &running, 3600, 60), &pace),
        Verdict::Leave
    );
    assert_eq!(verdict(&seen(false, &running, 5, 5), &pace), Verdict::Wait);
    assert_eq!(
        verdict(&seen(false, &running, 5, 20), &pace),
        Verdict::Leave
    );
    assert!(matches!(
        verdict(&seen(false, &running, 12, 12), &pace),
        Verdict::Kill(_)
    ));
    let starting = beat(7, None, Phase::Starting, 600);
    assert_eq!(
        verdict(&seen(false, &starting, 60, 60), &pace),
        Verdict::Leave
    );
}

#[test]
fn a_run_folder_with_nobody_alive_goes() {
    let pace = Pace::default();
    let gone = Predecessor {
        supervisor_alive: false,
        app_alive: false,
        beat: None,
        silent: Duration::ZERO,
        watched: Duration::ZERO,
    };
    assert_eq!(verdict(&gone, &pace), Verdict::Remove);
    let watched = Predecessor {
        supervisor_alive: true,
        ..gone
    };
    assert_eq!(verdict(&watched, &pace), Verdict::Leave);
}

/// A run folder `name` in `home` whose supervisor is this process (alive)
/// or a process that ended (`alive` false), and whose app is `child`.
fn run_folder(home: &Path, name: &str, alive: bool, child: &Child, phase: Phase, phase_s: u64) {
    let dir = supervision::runs_dir(home).join(name);
    std::fs::create_dir_all(&dir).unwrap();
    let me = std::process::id();
    let ticks = supervision::start_ticks(None).unwrap();
    let status = SupervisorStatus {
        pid: me,
        // Another start than this process's: a supervisor that ended.
        start_ticks: Some(if alive { ticks } else { ticks + 1 }),
        ..SupervisorStatus::default()
    };
    supervision::write_json(&supervision::status_path(&dir), &status).unwrap();
    let pid = child.id();
    let app = beat(pid, supervision::start_ticks(Some(pid)), phase, phase_s);
    supervision::write_json(&supervision::beat_path(&dir), &app).unwrap();
}

#[test]
fn a_launch_ends_an_orphan_hung_quitting_and_leaves_a_healthy_app_alone() {
    let home = tempfile::tempdir().unwrap();
    let mut orphan = Command::new("sleep").arg("600").spawn().unwrap();
    let mut healthy = Command::new("sleep").arg("600").spawn().unwrap();
    run_folder(
        home.path(),
        "supervisor-1",
        false,
        &orphan,
        Phase::Quitting,
        3600,
    );
    run_folder(
        home.path(),
        "supervisor-2",
        true,
        &healthy,
        Phase::Running,
        0,
    );
    let pace = Pace {
        tick: Duration::from_millis(20),
        ..Pace::default()
    };

    settle(home.path(), &pace);

    let status = orphan.wait().unwrap();
    assert_eq!(
        std::os::unix::process::ExitStatusExt::signal(&status),
        Some(9)
    );
    assert!(healthy.try_wait().unwrap().is_none(), "left alone");
    let runs = supervision::runs_dir(home.path());
    assert!(!runs.join("supervisor-1").exists(), "nobody is left in it");
    assert!(runs.join("supervisor-2").exists());
    let journal = std::fs::read_to_string(&supervision::journal_paths(home.path())[0]).unwrap();
    assert!(
        journal.contains("\"event\":\"app_taken_over\""),
        "{journal}"
    );
    assert!(
        journal.contains("\"event\":\"relaunch_waited\""),
        "{journal}"
    );
    healthy.kill().unwrap();
    healthy.wait().unwrap();
}
