//! The supervisor's environment and its records in the journal.

use super::super::supervisor::{from_env, recent_in, title, RECENT};
use super::*;
use crate::app_log::watchdog::{LAST_END, RESTARTED_AT, RESTARTS, STARTED_AT, SUPERVISED};

#[test]
fn the_supervisor_says_whether_it_watches_and_how_often_it_restarted() {
    let off = from_env(|_| None);
    assert!(!off.on);
    assert_eq!(title(&watching()), "Watching the app");
    let restarted = Supervisor {
        on: true,
        restarts: 2,
        last: Some(("froze".to_string(), 0)),
        started_ms: None,
    };
    let said = title(&restarted);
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
        }
    );
}

#[test]
fn the_supervisors_recent_are_its_records_the_newest_last() {
    let mut journal = String::from("cut off line\"}\n");
    journal.push_str(r#"{"at":"2026-12-01T10:00:00.000Z","event":"heartbeat"}"#);
    journal.push('\n');
    for minute in 0..12 {
        journal.push_str(&format!(
            r#"{{"at":"2026-12-01T10:{minute:02}:00.000Z","event":"app_restart","how":"froze","pause_s":2}}"#
        ));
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
