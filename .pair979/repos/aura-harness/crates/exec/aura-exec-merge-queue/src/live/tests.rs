#![allow(clippy::unwrap_used)]

use super::*;
use crate::entry::{MergeRequest, Origin, QueuedPush};
use chrono::DateTime;

/// A queued entry `id` of `branch`.
pub(crate) fn entry(id: &str, branch: &str) -> MergeEntry {
    let mut state = crate::QueueState::default();
    state.enqueue(
        MergeRequest {
            push: QueuedPush {
                branch: branch.to_string(),
                head: format!("{branch}-head"),
                remote: None,
            },
            origin: Origin::default(),
        },
        Utc::now(),
    );
    let mut entry = state.entries.remove(0);
    entry.id = EntryId::new(id);
    entry
}

fn stages(marks: &[StageMark]) -> Vec<(Stage, Option<bool>)> {
    marks.iter().map(|mark| (mark.stage, mark.passed)).collect()
}

#[test]
fn a_run_marks_each_stage_as_it_ends() {
    let feed = Feed::new();
    let (a, b) = (entry("q1", "aura/a"), entry("q2", "aura/b"));
    feed.begin(&[a.clone(), b.clone()]);
    feed.stage(Stage::Merge, "merging with main");
    feed.stage(Stage::Build, "building");
    let marks = feed.marks(&a.id);
    assert_eq!(
        stages(&marks),
        [(Stage::Merge, Some(true)), (Stage::Build, None)]
    );
    assert_eq!(feed.marks(&b.id), marks, "a batch's entries alike");
    feed.stage(Stage::Test, "testing");
    feed.end(false);
    assert_eq!(
        stages(&feed.take_marks(&a.id)),
        [
            (Stage::Merge, Some(true)),
            (Stage::Build, Some(true)),
            (Stage::Test, Some(false))
        ]
    );
    assert!(feed.marks(&a.id).is_empty(), "taken");
    feed.line("after the run", Tone::Plain);
    assert!(feed.marks(&b.id).iter().all(|m| m.ended_at.is_some()));
}

#[test]
fn a_new_merge_step_starts_the_marks_over() {
    let feed = Feed::new();
    let a = entry("q1", "aura/a");
    feed.begin(std::slice::from_ref(&a));
    feed.stage(Stage::Merge, "merging");
    feed.stage(Stage::Build, "building");
    // The target moved: the run starts again.
    feed.stage(Stage::Merge, "merging again");
    assert_eq!(stages(&feed.marks(&a.id)), [(Stage::Merge, None)]);
}

#[test]
fn a_new_listener_gets_the_steps_and_lines_then_the_latest_status() {
    let feed = Feed::new();
    let a = entry("q1", "aura/a");
    feed.begin(std::slice::from_ref(&a));
    feed.stage(Stage::Build, "building");
    feed.status("compiling serde");
    feed.status("compiling tokio");
    feed.line("harness: building", Tone::Plain);
    feed.tests(3, 10);
    let (sent, mut rx) = feed.subscribe();
    let kinds: Vec<LiveKind> = sent.into_iter().map(|event| event.kind).collect();
    assert_eq!(kinds.len(), 4, "{kinds:?}");
    assert!(kinds.contains(&LiveKind::Status {
        text: "compiling tokio".to_string()
    }));
    assert!(!kinds.contains(&LiveKind::Status {
        text: "compiling serde".to_string()
    }));
    assert!(kinds.contains(&LiveKind::Tests { done: 3, total: 10 }));
    feed.end(true);
    let ended = rx.try_recv().unwrap();
    assert_eq!(ended.kind, LiveKind::Ended { passed: true });
    assert_eq!((ended.id, ended.branch), (a.id, a.branch));
}

#[test]
fn the_backlog_keeps_the_newest_events() {
    let feed = Feed::new();
    feed.begin(&[entry("q1", "aura/a")]);
    for n in 0..BACKLOG + 5 {
        feed.line(format!("line {n}"), Tone::Plain);
    }
    let (sent, _) = feed.subscribe();
    assert_eq!(sent.len(), BACKLOG);
    assert_eq!(
        sent.first().map(|event| event.kind.clone()),
        Some(LiveKind::Line {
            text: "line 5".to_string(),
            tone: Tone::Plain
        })
    );
}

#[test]
fn an_event_round_trips_through_json() {
    let event = LiveEvent {
        id: EntryId::new("q4"),
        branch: "aura/x".to_string(),
        head: "abc".to_string(),
        at: DateTime::from_timestamp(1_700_000_000, 0).unwrap(),
        kind: LiveKind::Stage {
            stage: Stage::Test,
            said: "testing".to_string(),
        },
    };
    let json = serde_json::to_string(&event).unwrap();
    assert!(json.contains(r#""kind":"stage""#), "{json}");
    assert_eq!(serde_json::from_str::<LiveEvent>(&json).unwrap(), event);
}

#[test]
fn a_recording_feed_keeps_each_run_s_whole_output_per_entry() {
    let dir = tempfile::tempdir().unwrap();
    let logs = RunLogs::new(dir.path().to_path_buf());
    let feed = Feed::recording(logs.clone());
    let (mut a, mut b) = (entry("q1", "aura/a"), entry("q2", "aura/b"));
    (a.attempts, b.attempts) = (1, 2);
    feed.begin(&[a.clone(), b.clone()]);
    feed.stage(Stage::Test, "test: cargo test");
    feed.say("merged with main", Tone::Plain);
    feed.output(b"running 2 tests\ntest x ... ok\n");
    feed.line("parsed from the output, not written twice", Tone::Plain);
    feed.end(true);
    feed.output(b"after the run\n");

    let a_log = std::fs::read_to_string(logs.path(&a.id, 1)).unwrap();
    let b_log = std::fs::read_to_string(logs.path(&b.id, 2)).unwrap();
    assert!(
        a_log.starts_with("── q1 · aura/a @ aura/a-h · attempt 1 · "),
        "{a_log}"
    );
    assert!(
        a_log.contains("── q2 · aura/b"),
        "a batch's header names each entry"
    );
    for wanted in [
        "▸ test · test: cargo test",
        "merged with main",
        "test x ... ok",
        "▸ landed",
    ] {
        assert!(a_log.contains(wanted), "{wanted:?} in {a_log}");
    }
    assert!(!a_log.contains("parsed from the output"));
    assert!(!a_log.contains("after the run"));
    assert_eq!(a_log, b_log, "a batch's entries alike");
}
