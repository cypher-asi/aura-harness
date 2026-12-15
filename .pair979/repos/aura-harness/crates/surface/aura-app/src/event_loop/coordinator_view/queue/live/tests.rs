use super::testing_live;
use aura_exec_merge_queue::{MergeRequest, Origin, QueuePage, QueueState, QueuedPush};
use aura_ui::events::{
    CheckView, FeedLineView, FeedTone, MergeLiveView, PulseView, RunningTestView, StageView,
    WaitingView,
};
use chrono::{DateTime, TimeZone, Utc};
use serde_json::{json, Value};

const T: i64 = 1_700_000_000;

fn at(seconds: i64) -> DateTime<Utc> {
    Utc.timestamp_opt(T + seconds, 0)
        .single()
        .unwrap_or_default()
}

/// A queue whose one entry, q1, is under test since `at(0)`, and another
/// waits.
fn page(tested_by: Option<&str>) -> QueuePage {
    let mut state = QueueState::default();
    for branch in ["aura/a-rus1", "aura/b-rus2"] {
        let request = MergeRequest {
            push: QueuedPush {
                branch: branch.to_string(),
                head: format!("{branch}-head"),
                remote: Some("origin".to_string()),
            },
            origin: Origin::default(),
        };
        state.enqueue(request, at(-10));
    }
    state.claim_next(at(0));
    state.entries[0].tested_by = tested_by.map(str::to_string);
    QueuePage {
        entries: state.entries,
        older: 0,
        held: None,
        hold: None,
        paused: None,
        cleared: None,
        claims: None,
    }
}

fn stage(name: &str, usual: i64, started: Option<i64>, ended: Option<i64>) -> StageView {
    StageView {
        stage: name.to_string(),
        said: (name == "test").then(|| "cargo nextest".to_string()),
        started: started.map(|s| T + s),
        ended: ended.map(|s| T + s),
        passed: ended.map(|_| true),
        usual: Some(usual),
    }
}

/// q1 live: merged and built, halfway through its tests, last heard at
/// `heard` seconds, with `lines` feed lines.
fn live(heard: i64, lines: usize) -> MergeLiveView {
    let mut view = MergeLiveView {
        id: "q1".to_string(),
        running: true,
        started: Some(T),
        stages: vec![
            stage("merge", 60, Some(0), Some(60)),
            stage("build", 240, Some(60), Some(300)),
            stage("test", 300, Some(300), None),
            stage("land", 60, None, None),
        ],
        tests: Some((50, 100)),
        status: Some("running parser::tests".to_string()),
        heard: Some(T + heard),
        ..MergeLiveView::default()
    };
    for n in 0..lines {
        view.push_line(FeedLineView {
            at: T + 300,
            text: format!("line {n} {}", "x".repeat(300)),
            tone: if n + 1 == lines {
                FeedTone::Bad
            } else {
                FeedTone::Plain
            },
            stage: None,
        });
    }
    view
}

fn only(runs: &[Value]) -> &Value {
    assert_eq!(runs.len(), 1, "one run under test: {runs:?}");
    &runs[0]
}

#[test]
fn a_run_here_says_its_step_progress_tests_and_last_lines() {
    let runs = testing_live(&page(None), &[live(390, 8)], Some(T), at(400));
    let run = only(&runs);
    assert_eq!(run["id"], "q1");
    assert_eq!(run["tested_on"], "this computer");
    assert_eq!(run["step"], "test");
    assert_eq!(run["step_said"], "cargo nextest");
    assert_eq!(run["status"], "running parser::tests");
    // 60 + 240 done and half of 300, of 660 seconds of usual steps.
    assert_eq!(run["percent"], 68);
    assert_eq!(run["elapsed_minutes"], 6);
    assert_eq!(run["tests"], json!({"done": 50, "total": 100}));
    let lines = run["last_lines"].as_array().cloned().unwrap_or_default();
    assert_eq!(lines.len(), 5, "the newest five");
    let first = lines[0]["text"].as_str().unwrap_or_default();
    assert!(first.starts_with("line 3 "), "{first}");
    assert_eq!(first.chars().count(), 200, "cut");
    assert_eq!(lines[4]["failed"], true, "a failed line says so");
    assert!(lines[0].get("failed").is_none());
    assert_eq!(run["heard_at"], at(390).to_rfc3339());
    assert_eq!(run["quiet_minutes"], Value::Null);
    assert_eq!(run["stuck"], false);
    assert_eq!(run["state"], "talking");
    assert_eq!(run["heartbeat_at"], Value::Null);
    assert_eq!(
        run["runner_heard_at"],
        Value::Null,
        "the runner is no part of a run here"
    );
}

#[test]
fn a_silent_cloud_run_reads_as_stuck_with_when_the_runner_answered() {
    let page = page(Some("runner:aura-queue-8ca31cee"));
    let now = at(300 + 11 * 60);
    let runs = testing_live(&page, &[live(300, 0)], Some(T + 900), now);
    let run = only(&runs);
    assert_eq!(run["tested_on"], "aura-queue-8ca31cee");
    assert_eq!(run["quiet_minutes"], 11);
    assert_eq!(run["stuck"], true);
    assert_eq!(run["state"], "quiet", "no heartbeat to tell why");
    assert_eq!(run["state_said"], "no word for 11 min");
    assert_eq!(run["check"], Value::Null);
    assert_eq!(run["runner_heard_at"], at(900).to_rfc3339());
    assert_eq!(run["last_lines"], json!([]));
}

#[test]
fn a_run_the_queue_does_not_follow_still_names_itself() {
    let runs = testing_live(&page(None), &[], None, at(60));
    let run = only(&runs);
    assert_eq!(run["id"], "q1");
    assert_eq!(run["tested_on"], "this computer");
    assert_eq!(run["step"], Value::Null);
    assert_eq!(run["percent"], Value::Null);
    assert_eq!(run["stuck"], false);
}

/// q1 silent since 300 s, at 300 s + 17 min, its runner's last heartbeat
/// `beat_ago` seconds before then, its check `alive` and idle `idle` s.
fn beating(beat_ago: i64, alive: Option<bool>, idle: u64) -> (MergeLiveView, DateTime<Utc>) {
    let now = 300 + 17 * 60;
    let mut view = live(300, 0);
    view.pulse = Some(PulseView {
        at: T + now - beat_ago,
        every: 15,
        check: Some(CheckView {
            command: "bash .aura/queue-check.sh test".to_string(),
            running: Some("cargo nextest run --no-tests=pass -p aura-app".to_string()),
            alive,
            processes: 6,
            cpu_secs: 2_480,
            idle_secs: idle,
            compiled: 412,
            tests_finished: 1_890,
            tests_running: vec![RunningTestView {
                name: "aura_app tests::waits_for_the_hub".to_string(),
                secs: 610,
            }],
        }),
        waiting: None,
    });
    (view, at(now))
}

#[test]
fn a_silent_run_whose_check_uses_cpu_is_working_not_stuck() {
    let (view, now) = beating(5, Some(true), 0);
    let runs = testing_live(
        &page(Some("runner:aura-queue-8ca31cee")),
        &[view],
        Some(T),
        now,
    );
    let run = only(&runs);
    assert_eq!(run["quiet_minutes"], 17);
    assert_eq!(run["state"], "working");
    assert_eq!(run["state_said"], "quiet 17 min, working");
    assert_eq!(run["stuck"], false);
    assert_eq!(run["heartbeat_at"], at(300 + 17 * 60 - 5).to_rfc3339());
    assert_eq!(
        run["check"],
        json!({
            "command": "bash .aura/queue-check.sh test",
            "running": "cargo nextest run --no-tests=pass -p aura-app",
            "alive": true,
            "processes": 6,
            "cpu_seconds": 2480,
            "idle_seconds": 0,
            "crates_compiled": 412,
            "tests_finished": 1890,
            "tests_running": [{"name": "aura_app tests::waits_for_the_hub", "seconds": 610}],
        })
    );
}

#[test]
fn a_silent_run_whose_check_sits_idle_is_stuck_as_likely_hung() {
    let (view, now) = beating(5, Some(true), 8 * 60);
    let runs = testing_live(&page(None), &[view], None, now);
    let run = only(&runs);
    assert_eq!(run["state"], "idle");
    assert_eq!(run["state_said"], "idle 8 min, likely hung");
    assert_eq!(run["stuck"], true);
}

#[test]
fn a_run_whose_check_or_runner_is_gone_is_dead() {
    let (gone, now) = beating(5, Some(false), 0);
    let runs = testing_live(&page(None), &[gone], None, now);
    assert_eq!(only(&runs)["state"], "dead");
    assert_eq!(only(&runs)["state_said"], "its check's processes are gone");
    assert_eq!(only(&runs)["stuck"], true);

    let (silent, now) = beating(5 * 60, Some(true), 0);
    let runs = testing_live(&page(None), &[silent], None, now);
    assert_eq!(only(&runs)["state"], "dead");
    assert_eq!(only(&runs)["state_said"], "no heartbeat for 5 min");
    assert_eq!(only(&runs)["stuck"], true);
}

#[test]
fn a_quiet_land_step_says_which_github_check_it_waits_on() {
    let (mut view, now) = beating(5, Some(true), 0);
    if let Some(pulse) = &mut view.pulse {
        pulse.check = None;
        pulse.waiting = Some(WaitingView {
            what: "GitHub check cargo test on PR #889".to_string(),
            since: T + 600,
        });
    }
    let runs = testing_live(&page(None), &[view], None, now);
    let run = only(&runs);
    assert_eq!(run["state"], "waiting");
    assert_eq!(
        run["state_said"],
        "quiet 17 min, waiting 12 min on GitHub check cargo test on PR #889"
    );
    assert_eq!(run["stuck"], false);
    assert_eq!(
        run["waiting_on"]["what"],
        "GitHub check cargo test on PR #889"
    );
    assert_eq!(run["waiting_on"]["minutes"], 12);
}
