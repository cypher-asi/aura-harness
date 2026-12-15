#![allow(clippy::unwrap_used)]

use super::*;
use aura_exec_merge_queue::{MergeRequest, Origin, QueueState, QueuedPush, RunOutcome, StageMark};

fn push(branch: &str) -> MergeRequest {
    MergeRequest {
        push: QueuedPush {
            branch: branch.to_string(),
            head: format!("{branch}-head"),
            remote: None,
        },
        origin: Origin::default(),
    }
}

fn at(minutes: i64) -> DateTime<Utc> {
    DateTime::from_timestamp(1_700_000_000, 0).unwrap() + Duration::minutes(minutes)
}

fn mark(stage: Stage, from: i64, to: Option<i64>) -> StageMark {
    StageMark {
        stage,
        started_at: at(from),
        ended_at: to.map(at),
        passed: to.map(|_| true),
    }
}

/// A queue whose `aura/done` landed in 10 minutes (2 merge, 4 build,
/// 3 test, 1 land), `aura/run` under test since minute 100 in its build,
/// and `aura/a`, a parked `aura/p` and `aura/b` waiting.
fn queue() -> QueueState {
    let mut state = QueueState::default();
    for branch in ["aura/done", "aura/run", "aura/a", "aura/p", "aura/b"] {
        state.enqueue(push(branch), at(0));
    }
    let done = state.claim_next(at(0)).unwrap().id;
    state.set_stages(
        &done,
        vec![
            mark(Stage::Merge, 0, Some(2)),
            mark(Stage::Build, 2, Some(6)),
            mark(Stage::Test, 6, Some(9)),
            mark(Stage::Land, 9, Some(10)),
        ],
    );
    let merged = RunOutcome::Merged {
        merged: "m".to_string(),
        note: String::new(),
        pr: None,
    };
    state.finish(&done, merged, at(10));
    let run = state.claim_next(at(100)).unwrap().id;
    state.set_stages(
        &run,
        vec![
            mark(Stage::Merge, 100, Some(101)),
            mark(Stage::Build, 101, None),
        ],
    );
    state.entries[3].parked_at = Some("tip".to_string());
    state
}

#[test]
fn each_open_entry_is_followed_with_its_steps_place_and_start() {
    let state = queue();
    let page = QueuePage {
        entries: state.entries.clone(),
        ..QueuePage::default()
    };
    let feed = Feed::new();
    feed.begin(&state.entries[1..2]);
    feed.stage(Stage::Build, "build: cargo build");
    feed.line("harness: building", Tone::Plain);
    feed.status("compiling serde");
    let views = live_views(&page, &feed, at(102));
    let ids: Vec<&str> = views.iter().map(|view| view.id.as_str()).collect();
    assert_eq!(
        ids,
        ["q2", "q3", "q5", "q4"],
        "running, then the line, then the parked"
    );

    let run = &views[0];
    assert!(run.running);
    assert_eq!(run.started, Some(at(100).timestamp()));
    let build = &run.stages[1];
    assert_eq!(build.stage, "build");
    assert_eq!(build.usual, Some(4 * 60));
    assert_eq!(build.said.as_deref(), Some("build: cargo build"));
    assert_eq!(
        (build.started, build.ended),
        (Some(at(101).timestamp()), None)
    );
    assert_eq!(run.lines.len(), 1);
    assert_eq!(
        run.lines[0].stage.as_deref(),
        Some("build"),
        "said in the build"
    );
    assert_eq!(run.status.as_deref(), Some("compiling serde"));
    assert_eq!(run.place, None);
    let newest = feed.subscribe().0.iter().map(|e| e.at.timestamp()).max();
    assert_eq!(run.heard, newest, "heard when its feed last said anything");
    assert_eq!(views[1].heard, None, "a waiting merge isn't heard from");

    // The run has 3 build, 3 test and 1 land minutes left at minute 102.
    let (a, b, p) = (&views[1], &views[2], &views[3]);
    assert_eq!((a.place, a.starts), (Some(1), Some(at(109).timestamp())));
    assert_eq!((p.place, p.starts), (None, None), "parked");
    assert_eq!((b.place, b.starts), (Some(2), Some(at(119).timestamp())));
    assert!(a.stages.iter().all(|stage| stage.started.is_none()));
}

#[test]
fn in_flight_s_order_and_places_agree_with_what_each_entry_waits_behind() {
    let now = at(10);
    let mut state = QueueState::default();
    for head in ["h1", "h2"] {
        let mut request = push("aura/x");
        request.push.head = head.to_string();
        state.enqueue(request, now);
        let id = state.claim_next(now).unwrap().id;
        state.finish(&id, RunOutcome::Failed("tests failed".into()), now);
    }
    for branch in ["aura/x", "aura/a", "aura/b", "aura/c"] {
        let mut request = push(branch);
        request.push.head = format!("{branch}-3");
        state.enqueue(request, now);
    }
    // aura/x failed twice in a row, so its new entry (q3) waits a minute:
    // q4 runs instead, and q5 and q6 make the line.
    assert_eq!(state.claim_next(now).unwrap().id.as_str(), "q4");
    let page = QueuePage {
        entries: state.entries.clone(),
        ..QueuePage::default()
    };
    let views = live_views(&page, &Feed::new(), now);
    let listed: Vec<(&str, Option<usize>)> = (views.iter())
        .map(|view| (view.id.as_str(), view.place))
        .collect();
    assert_eq!(
        listed,
        [("q4", None), ("q5", Some(1)), ("q6", Some(2)), ("q3", None)]
    );
    let waits = aura_exec_merge_queue::waits(&page, "main", now);
    let said = |id: &str| waits.get(&EntryId::new(id)).cloned().unwrap_or_default();
    assert_eq!(said("q5"), "next, after q4 finishes testing");
    assert_eq!(said("q6"), "waits behind q5");
    assert!(said("q3").starts_with("waits until "), "{}", said("q3"));
}

#[test]
fn lines_status_and_counts_go_to_the_tab_and_steps_send_the_whole_queue() {
    let event = |kind| LiveEvent {
        id: EntryId::new("q2"),
        branch: "aura/run".to_string(),
        head: "h".to_string(),
        at: at(1),
        kind,
    };
    let line = LiveKind::Line {
        text: "FAIL: x".to_string(),
        tone: Tone::Bad,
    };
    assert_eq!(
        update_of(&event(line)),
        Some(LiveUpdate::Line(FeedLineView {
            at: at(1).timestamp(),
            text: "FAIL: x".to_string(),
            tone: FeedTone::Bad,
            stage: None,
        }))
    );
    assert_eq!(
        update_of(&event(LiveKind::Tests { done: 3, total: 9 })),
        Some(LiveUpdate::Tests(3, 9))
    );
    let stage = LiveKind::Stage {
        stage: Stage::Land,
        said: "landing".to_string(),
    };
    assert_eq!(update_of(&event(stage)), None);
    assert_eq!(update_of(&event(LiveKind::Ended { passed: true })), None);
}

#[test]
fn a_run_whose_events_have_not_come_shows_none_of_the_last_runs() {
    let state = queue();
    let page = QueuePage {
        entries: state.entries.clone(),
        ..QueuePage::default()
    };
    let run = &state.entries[1];
    let earlier = |minute, kind| LiveEvent {
        id: run.id.clone(),
        branch: run.branch.clone(),
        head: run.head.clone(),
        at: at(minute),
        kind,
    };
    let feed = Feed::new();
    let merge = LiveKind::Stage {
        stage: Stage::Merge,
        said: "merging a batch of 4 with main".to_string(),
    };
    feed.send(earlier(80, merge));
    let ended = LiveKind::Line {
        text: "the batch ended; its entries run again".to_string(),
        tone: Tone::Plain,
    };
    feed.send(earlier(90, ended));
    feed.send(earlier(90, LiveKind::Ended { passed: false }));

    let views = live_views(&page, &feed, at(102));
    let view = &views[0];
    assert_eq!(view.id, run.id.as_str());
    assert!(view.lines.is_empty(), "no earlier lines: {:?}", view.lines);
    assert_eq!(view.heard, None, "not heard from since it started");
    assert!(view.stages.iter().all(|stage| stage.said.is_none()));
    assert_eq!(
        view.quiet_at(at(102).timestamp()),
        None,
        "2 minutes into its run, counted from its start"
    );
}

#[test]
fn a_heartbeat_reaches_the_view_without_counting_as_the_run_speaking() {
    let state = queue();
    let page = QueuePage {
        entries: state.entries.clone(),
        ..QueuePage::default()
    };
    let run = &state.entries[1];
    let event = |minute, kind| LiveEvent {
        id: run.id.clone(),
        branch: run.branch.clone(),
        head: run.head.clone(),
        at: at(minute),
        kind,
    };
    let feed = Feed::new();
    let status = LiveKind::Status {
        text: "compiling aura".to_string(),
    };
    feed.send(event(101, status));
    let pulse = aura_exec_merge_queue::Pulse {
        every_secs: 15,
        check: Some(aura_exec_merge_queue::CheckPulse {
            command: "bash .aura/queue-check.sh test".to_string(),
            alive: Some(true),
            cpu_secs: 900,
            tests_running: vec![aura_exec_merge_queue::RunningTest {
                name: "aura_app tests::slow".to_string(),
                secs: 70,
            }],
            ..aura_exec_merge_queue::CheckPulse::default()
        }),
        waiting: None,
    };
    feed.send(event(118, LiveKind::Pulse(pulse)));

    let views = live_views(&page, &feed, at(118));
    let view = &views[0];
    assert_eq!(
        view.heard,
        Some(at(101).timestamp()),
        "the status, not the beat"
    );
    let beat = view.pulse.as_ref().unwrap();
    assert_eq!((beat.at, beat.every), (at(118).timestamp(), 15));
    let check = beat.check.as_ref().unwrap();
    assert_eq!((check.alive, check.cpu_secs), (Some(true), 900));
    assert_eq!(check.tests_running[0].name, "aura_app tests::slow");
    let quiet = view.quiet_at(at(118).timestamp()).unwrap();
    assert_eq!(quiet.label(), "quiet 17 min, working");
    assert!(!quiet.stuck);
}
