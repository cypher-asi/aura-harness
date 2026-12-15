//! The supervisor's environment, whether it still watches, and its
//! records in its journal.

use super::super::supervisor::{
    from_env, liveness, recent_across, recent_in, title, Liveness, RECENT, STALE_AFTER,
};
use super::super::watch::liveness_now;
use super::*;
use crate::app_log::supervision::{self, SeqClock, SupervisorStatus, RUN_DIR, SUPERVISOR_PID};
use crate::app_log::watchdog::{LAST_END, RESTARTED_AT, RESTARTS, STARTED_AT, SUPERVISED};
use std::path::PathBuf;
use std::time::{Duration, Instant};

#[test]
fn the_supervisor_says_whether_it_watches_and_how_often_it_restarted() {
    let off = from_env(|_| None);
    assert!(!off.on);
    assert_eq!(title(&watching(), Liveness::Watching), "Watching the app");
    let restarted = Supervisor {
        on: true,
        restarts: 2,
        last: Some(("froze".to_string(), 0)),
        ..Supervisor::default()
    };
    let said = title(&restarted, Liveness::Watching);
    assert!(
        said.contains("2 times") && said.ends_with("after it froze"),
        "{said}"
    );
}

#[test]
fn the_supervisors_environment_says_how_it_started_the_app() {
    let env = [
        (SUPERVISED, "1"),
        (RESTARTS, "3"),
        (LAST_END, "panicked"),
        (RESTARTED_AT, "9000"),
        (STARTED_AT, "1000"),
        (RUN_DIR, "/home/u/.aura/run/supervisor-41"),
        (SUPERVISOR_PID, "41"),
    ];
    let seen = from_env(|name| {
        env.iter()
            .find(|(key, _)| *key == name)
            .map(|(_, value)| (*value).to_string())
    });
    assert_eq!(
        seen,
        Supervisor {
            on: true,
            restarts: 3,
            last: Some(("panicked".to_string(), 9000)),
            started_ms: Some(1000),
            run: Some((PathBuf::from("/home/u/.aura/run/supervisor-41"), 41)),
        }
    );
}

#[test]
fn a_supervisor_that_is_no_longer_the_parent_is_dead_and_a_silent_one_stale() {
    let fresh = Some(Duration::from_secs(5));
    assert_eq!(liveness(Some(41), Some(41), fresh), Liveness::Watching);
    assert_eq!(
        liveness(Some(41), Some(1), fresh),
        Liveness::Dead { pid: 41 },
        "this app was given to init"
    );
    assert_eq!(
        liveness(Some(41), Some(41), Some(STALE_AFTER)),
        Liveness::Stale { silent_s: Some(30) }
    );
    assert_eq!(
        liveness(Some(41), Some(41), None),
        Liveness::Stale { silent_s: None },
        "no status at all"
    );
    assert_eq!(
        liveness(None, Some(1), None),
        Liveness::Watching,
        "an older supervisor can't be checked"
    );
}

#[cfg(unix)]
#[test]
fn a_status_that_stops_changing_goes_stale_on_the_apps_own_clock() {
    let parent = super::super::supervisor::parent_pid().unwrap();
    let seen = Supervisor {
        on: true,
        run: Some((PathBuf::from("/nowhere"), parent)),
        ..Supervisor::default()
    };
    let status = |seq| SupervisorStatus {
        pid: parent,
        seq,
        ..SupervisorStatus::default()
    };
    let start = Instant::now();
    let mut clock = SeqClock::default();
    let at = |secs| start + Duration::from_secs(secs);
    assert_eq!(
        liveness_now(&seen, Some(&status(1)), &mut clock, at(0)),
        Liveness::Watching
    );
    assert_eq!(
        liveness_now(&seen, Some(&status(2)), &mut clock, at(25)),
        Liveness::Watching
    );
    assert_eq!(
        liveness_now(&seen, Some(&status(2)), &mut clock, at(60)),
        Liveness::Stale { silent_s: Some(35) }
    );
    assert_eq!(
        liveness_now(&seen, Some(&status(3)), &mut clock, at(61)),
        Liveness::Watching,
        "it moves again"
    );
}

fn restart_line(minute: u32) -> String {
    format!(
        r#"{{"at":"2026-12-01T10:{minute:02}:00.000Z","event":"app_restart","how":"froze","pause_s":2}}"#
    )
}

#[test]
fn the_supervisors_recent_are_its_records_the_newest_last() {
    let mut journal = String::from("cut off line\"}\n");
    journal.push_str(r#"{"at":"2026-12-01T10:00:00.000Z","event":"heartbeat"}"#);
    journal.push('\n');
    for minute in 0..12 {
        journal.push_str(&restart_line(minute));
        journal.push('\n');
    }
    journal.push_str(
        r#"{"at":"2026-12-01T11:00:00.000Z","event":"app_gave_up","why":"it crashed too often"}"#,
    );
    let recent = recent_in(&journal);
    assert_eq!(recent.len(), RECENT);
    assert_eq!(
        recent[0].text,
        "Started the app again after it froze, 2 s later"
    );
    let last = recent.last().unwrap();
    assert_eq!(last.text, "Gave up starting the app: it crashed too often");
    let at = chrono::DateTime::parse_from_rfc3339("2026-12-01T11:00:00Z").unwrap();
    assert_eq!(last.at_ms, u64::try_from(at.timestamp_millis()).unwrap());
    assert!(recent.windows(2).all(|pair| pair[0].at_ms <= pair[1].at_ms));
}

#[test]
fn recent_reads_across_a_rollover_of_the_journal() {
    let dir = tempfile::tempdir().unwrap();
    let paths = supervision::journal_paths(dir.path());
    std::fs::create_dir_all(paths[0].parent().unwrap()).unwrap();
    let lines = |minutes: std::ops::Range<u32>| -> String {
        minutes.map(|minute| restart_line(minute) + "\n").collect()
    };
    std::fs::write(&paths[1], lines(0..3)).unwrap();
    std::fs::write(&paths[0], lines(3..5)).unwrap();
    let recent = recent_across(&paths);
    assert_eq!(
        recent.len(),
        5,
        "yesterday's restart in the rotated file too"
    );
    assert!(recent.windows(2).all(|pair| pair[0].at_ms < pair[1].at_ms));
    std::fs::write(&paths[2], lines(0..20)).unwrap();
    std::fs::write(&paths[1], lines(20..21)).unwrap();
    std::fs::write(&paths[0], "").unwrap();
    let recent = recent_across(&paths);
    assert_eq!(recent.len(), RECENT);
    let last = chrono::DateTime::parse_from_rfc3339("2026-12-01T10:20:00Z").unwrap();
    assert_eq!(
        recent.last().unwrap().at_ms,
        u64::try_from(last.timestamp_millis()).unwrap()
    );
}

#[test]
fn records_written_through_a_rotating_journal_all_read_back() {
    let dir = tempfile::tempdir().unwrap();
    let paths = supervision::journal_paths(dir.path());
    for minute in 0..6 {
        supervision::append_limited(&paths[0], 250, &restart_line(minute));
    }
    let rotated = paths.iter().filter(|path| path.exists()).count();
    assert!(rotated >= 2, "it rolled over");
    let recent = recent_across(&paths);
    assert_eq!(recent.len(), 6, "{recent:?}");
}

#[test]
fn the_supervisors_new_records_read_as_short_lines() {
    let journal = [
        r#"{"at":"2026-12-01T10:00:00.000Z","event":"supervisor_start"}"#,
        r#"{"at":"2026-12-01T10:01:00.000Z","event":"app_unresponsive"}"#,
        r#"{"at":"2026-12-01T10:02:00.000Z","event":"app_quit_overdue","restart":false}"#,
        r#"{"at":"2026-12-01T10:03:00.000Z","event":"app_quit_overdue","restart":true}"#,
        r#"{"at":"2026-12-01T10:04:00.000Z","event":"app_unkillable","state":"D"}"#,
        r#"{"at":"2026-12-01T10:05:00.000Z","event":"supervisor_end","why":"the app quit"}"#,
    ]
    .join("\n");
    let texts: Vec<String> = recent_in(&journal).into_iter().map(|e| e.text).collect();
    assert_eq!(
        texts,
        [
            "Started watching the app",
            "Ended the app: it was frozen",
            "Ended the app: its quit hung",
            "Ended the app: its restart hung",
            "The app could not be ended (state D): the kernel holds it",
            "Stopped watching: the app quit",
        ]
    );
}
