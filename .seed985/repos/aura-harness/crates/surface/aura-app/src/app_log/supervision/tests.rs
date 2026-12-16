//! The run folder's files, the clock that ages them and the supervisor
//! journal.

use super::procfs::{start_ticks_in, state_in};
use super::*;

const S: fn(u64) -> Duration = Duration::from_secs;

fn beat(seq: u64, phase: Phase) -> AppBeat {
    AppBeat {
        pid: 42,
        start_ticks: Some(7),
        seq,
        stuck_ms: 1_500,
        phase,
        phase_ms: 300,
    }
}

#[test]
fn the_beat_and_the_status_round_trip_through_their_files() {
    let dir = tempfile::tempdir().unwrap();
    let path = beat_path(dir.path());
    write_json(&path, &beat(3, Phase::Quitting)).unwrap();
    assert_eq!(read_json::<AppBeat>(&path), Some(beat(3, Phase::Quitting)));
    let text = std::fs::read_to_string(&path).unwrap();
    assert!(text.contains("\"phase\":\"quitting\""), "{text}");
    let status = SupervisorStatus {
        pid: 9,
        start_ticks: None,
        started_ms: 1_000,
        seq: 2,
        child_pid: Some(42),
        restarts: 1,
    };
    write_json(&status_path(dir.path()), &status).unwrap();
    assert_eq!(read_json(&status_path(dir.path())), Some(status));
    let left: Vec<_> = std::fs::read_dir(dir.path()).unwrap().flatten().collect();
    assert_eq!(left.len(), 2, "no temp file is left behind");
}

#[test]
fn a_missing_or_partial_file_reads_as_nothing() {
    let dir = tempfile::tempdir().unwrap();
    let path = beat_path(dir.path());
    assert_eq!(read_json::<AppBeat>(&path), None);
    std::fs::write(&path, "{\"pid\":4").unwrap();
    assert_eq!(read_json::<AppBeat>(&path), None);
}

#[test]
fn the_seq_clock_ages_a_writer_from_its_last_change_on_the_readers_clock() {
    let start = Instant::now();
    let mut clock = SeqClock::default();
    assert_eq!(clock.see(None, start), None);
    assert_eq!(clock.see(Some((1, 1)), start), Some(Duration::ZERO));
    assert_eq!(clock.see(Some((1, 1)), start + S(20)), Some(S(20)));
    assert_eq!(clock.see(Some((1, 2)), start + S(21)), Some(Duration::ZERO));
    assert_eq!(clock.see(Some((1, 2)), start + S(25)), Some(S(4)));
    assert_eq!(
        clock.see(Some((2, 2)), start + S(26)),
        Some(Duration::ZERO),
        "another writer with the same seq is a change"
    );
}

#[test]
fn the_environment_names_the_run_folder_and_the_supervisor() {
    let env = |name: &str| match name {
        RUN_DIR => Some("/home/u/.aura/run/supervisor-5".to_string()),
        SUPERVISOR_PID => Some("5".to_string()),
        _ => None,
    };
    assert_eq!(
        from_env(env),
        Some((PathBuf::from("/home/u/.aura/run/supervisor-5"), 5))
    );
    assert_eq!(from_env(|_| None), None);
    let no_pid = |name: &str| (name == RUN_DIR).then(|| "/r".to_string());
    assert_eq!(from_env(no_pid), None);
    assert_eq!(
        run_dir(Path::new("/h"), 5),
        PathBuf::from("/h/run/supervisor-5")
    );
}

#[test]
fn a_stat_line_gives_its_state_and_start_past_a_bracketed_name() {
    let mut stat = String::from("43 (tokio (w) x) D 1");
    for field in 5..=21 {
        stat.push_str(&format!(" {field}"));
    }
    stat.push_str(" 987654 0 0");
    assert_eq!(state_in(&stat), Some('D'));
    assert_eq!(start_ticks_in(&stat), Some(987_654));
    assert_eq!(state_in("garbage"), None);
    assert_eq!(start_ticks_in("1 (x) S 1"), None);
}

#[cfg(target_os = "linux")]
#[test]
fn this_process_is_alive_and_an_ended_child_or_another_start_is_not() {
    let me = std::process::id();
    let ticks = start_ticks(None);
    assert!(ticks.is_some());
    assert_eq!(start_ticks(Some(me)), ticks);
    assert!(is_alive(me, ticks));
    assert!(!is_alive(me, ticks.map(|t| t + 1)), "a pid used again");
    let mut child = std::process::Command::new("true").spawn().unwrap();
    let pid = child.id();
    child.wait().unwrap();
    assert!(!is_alive(pid, None));
    let threads = threads_of(None);
    assert!(threads.as_array().is_some_and(|groups| !groups.is_empty()));
}

#[test]
fn the_supervisor_journal_rotates_and_keeps_two_older_files() {
    let dir = tempfile::tempdir().unwrap();
    let paths = journal_paths(dir.path());
    assert_eq!(paths.len(), 3);
    assert!(paths[0].ends_with("logs/supervisor.jsonl"));
    assert!(paths[2].ends_with("logs/supervisor.jsonl.2"));
    // 32 bytes a line: three fit in 100.
    for n in 0..12 {
        append_limited(
            &paths[0],
            100,
            &format!("{{\"n\":{n},\"pad\":\"{}\"}}", "x".repeat(15)),
        );
    }
    let lines: usize = paths
        .iter()
        .map(|path| {
            std::fs::read_to_string(path)
                .unwrap_or_default()
                .lines()
                .count()
        })
        .sum();
    assert_eq!(lines, 9, "three a file, three files");
    assert!(std::fs::read_to_string(&paths[0])
        .unwrap()
        .contains("\"n\":11"));
    assert!(std::fs::read_to_string(&paths[2])
        .unwrap()
        .contains("\"n\":3,"));
}

#[test]
fn a_supervisor_record_goes_to_both_journals() {
    let dir = tempfile::tempdir().unwrap();
    record(
        dir.path(),
        "app_restart",
        serde_json::json!({"how": "froze"}),
    );
    let own = std::fs::read_to_string(&journal_paths(dir.path())[0]).unwrap();
    let swarm = std::fs::read_to_string(dir.path().join("logs/swarm.jsonl")).unwrap();
    for text in [own, swarm] {
        let value: Value = serde_json::from_str(text.trim()).unwrap();
        assert_eq!(value["event"], "app_restart");
        assert_eq!(value["how"], "froze");
    }
}
