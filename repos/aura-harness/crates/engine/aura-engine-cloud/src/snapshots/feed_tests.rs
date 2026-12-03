//! What a gate's feed shows the starts watching it.

use super::*;
use crate::boot::StageState;
use tokio::sync::mpsc::error::TryRecvError;
use tokio::sync::mpsc::UnboundedReceiver;

/// Everything `rx` has received so far.
fn drain(rx: &mut UnboundedReceiver<BootEvent>) -> Vec<BootEvent> {
    std::iter::from_fn(|| rx.try_recv().ok()).collect()
}

/// The facts among `events`, in order.
fn facts(events: &[BootEvent]) -> Vec<(&str, &str)> {
    events
        .iter()
        .filter_map(|event| match event {
            BootEvent::Fact { key, value } => Some((key.as_str(), value.as_str())),
            _ => None,
        })
        .collect()
}

/// The log lines among `events`, in order.
fn lines(events: &[BootEvent]) -> Vec<&str> {
    events
        .iter()
        .filter_map(|event| match event {
            BootEvent::Log { line, .. } => Some(line.as_str()),
            _ => None,
        })
        .collect()
}

fn fact(key: &str, value: &str) -> BootEvent {
    BootEvent::Fact {
        key: key.into(),
        value: value.into(),
    }
}

fn line(n: usize) -> BootEvent {
    BootEvent::Log {
        stage: BootStage::Snapshot,
        stderr: false,
        line: format!("line {n}"),
    }
}

fn waiting(what: Option<&str>) -> BootEvent {
    BootEvent::Waiting {
        stage: BootStage::Snapshot,
        what: what.map(str::to_string),
        limit: None,
    }
}

fn progress(done: u64) -> BootEvent {
    BootEvent::Progress {
        stage: BootStage::Snapshot,
        done,
        total: 9,
    }
}

#[test]
fn a_start_joining_late_is_shown_the_latest_facts_the_last_lines_and_where_the_build_is() {
    let feed = BuildFeed::default();
    let _began = feed.begin(&BootReporter::none());
    feed.send(&fact("builder", "b1"));
    feed.send(&fact("snapshot", "building"));
    feed.send(&fact("builder", "b2"));
    for n in 0..50 {
        feed.send(&line(n));
    }
    feed.send(&progress(2));
    feed.send(&progress(3));
    feed.send(&waiting(Some("cargo fetch")));
    feed.send(&waiting(None));
    feed.send(&waiting(Some("cargo build")));

    let (boot, mut rx) = BootReporter::channel();
    let _joined = feed.join(&boot);
    let shown = drain(&mut rx);
    assert_eq!(
        facts(&shown),
        [
            (SHARED_BUILD, SHARED),
            ("builder", "b2"),
            ("snapshot", "building")
        ]
    );
    let shown_lines = lines(&shown);
    assert_eq!(shown_lines.len(), CATCH_UP_LINES);
    assert_eq!(shown_lines.first(), Some(&"line 10"));
    assert_eq!(shown_lines.last(), Some(&"line 49"));
    assert!(shown.contains(&progress(3)) && !shown.contains(&progress(2)));
    assert_eq!(shown.last(), Some(&waiting(Some("cargo build"))));

    feed.send(&waiting(None));
    let (later, mut later_rx) = BootReporter::channel();
    let _later = feed.join(&later);
    let shown = drain(&mut later_rx);
    assert!(
        !shown
            .iter()
            .any(|event| matches!(event, BootEvent::Waiting { .. })),
        "a cleared wait isn't shown: {shown:?}"
    );
}

#[test]
fn stages_are_not_passed_on() {
    let feed = BuildFeed::default();
    let (boot, mut rx) = BootReporter::channel();
    let _began = feed.begin(&boot);
    feed.send(&BootEvent::Plan(vec![BootStage::Snapshot]));
    feed.send(&BootEvent::Stage {
        stage: BootStage::Snapshot,
        state: StageState::Started,
    });
    feed.send(&line(1));
    assert_eq!(drain(&mut rx), [line(1)]);

    let (late, mut late_rx) = BootReporter::channel();
    let _joined = feed.join(&late);
    let shown = drain(&mut late_rx);
    assert!(
        !shown
            .iter()
            .any(|event| matches!(event, BootEvent::Stage { .. } | BootEvent::Plan(_))),
        "{shown:?}"
    );
}

#[test]
fn a_start_that_stops_watching_is_shown_nothing_more_and_let_go() {
    let feed = BuildFeed::default();
    let _began = feed.begin(&BootReporter::none());
    let (boot, mut rx) = BootReporter::channel();
    let joined = feed.join(&boot);
    drop(boot);
    feed.send(&line(1));
    assert_eq!(
        drain(&mut rx).last(),
        Some(&line(1)),
        "shown while it watches"
    );

    drop(joined);
    feed.send(&line(2));
    assert_eq!(
        rx.try_recv(),
        Err(TryRecvError::Disconnected),
        "nothing more, and the feed kept no copy of its reporter"
    );
}

#[test]
fn a_build_begun_again_shows_nothing_of_the_last_one() {
    let feed = BuildFeed::default();
    let began = feed.begin(&BootReporter::none());
    feed.send(&fact("builder", "b1"));
    feed.send(&line(1));
    feed.end();
    drop(began);
    let (boot, mut rx) = BootReporter::channel();
    let joined = feed.join(&boot);
    assert_eq!(
        drain(&mut rx),
        [],
        "no build under way: nothing to catch up on"
    );
    drop(joined);

    let _again = feed.begin(&BootReporter::none());
    feed.send(&line(2));
    let (late, mut late_rx) = BootReporter::channel();
    let _late = feed.join(&late);
    let shown = drain(&mut late_rx);
    assert_eq!(lines(&shown), ["line 2"]);
    assert_eq!(facts(&shown), [(SHARED_BUILD, SHARED)]);
}

#[test]
fn starts_waiting_before_a_build_begins_are_told_once_it_is_shared_and_when_it_is_over() {
    let feed = BuildFeed::default();
    let (waiter, mut waiter_rx) = BootReporter::channel();
    let waiting_start = feed.join(&waiter);
    assert_eq!(
        drain(&mut waiter_rx),
        [],
        "no build yet: the start holding the gate may only be checking"
    );

    let (starter, mut starter_rx) = BootReporter::channel();
    let began = feed.begin(&starter);
    feed.send(&line(1));
    assert_eq!(
        drain(&mut starter_rx),
        [line(1)],
        "its own build isn't shared"
    );
    let shown = drain(&mut waiter_rx);
    assert_eq!(facts(&shown), [(SHARED_BUILD, SHARED)]);
    assert_eq!(lines(&shown), ["line 1"]);

    feed.end();
    drop(began);
    let _next = feed.begin(&BootReporter::none());
    feed.send(&line(2));
    assert_eq!(
        drain(&mut waiter_rx),
        [line(2)],
        "told once, shown the next build"
    );

    feed.end();
    waiting_start.waited();
    assert_eq!(facts(&drain(&mut waiter_rx)), [(SHARED_BUILD, SHARED_OVER)]);
    let (checked, mut checked_rx) = BootReporter::channel();
    feed.join(&checked).waited();
    assert_eq!(
        drain(&mut checked_rx),
        [],
        "never told, so nothing to take back"
    );
}
