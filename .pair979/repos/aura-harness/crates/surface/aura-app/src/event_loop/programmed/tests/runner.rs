//! The merge runner's status and its state as an instance.

use super::super::runner::{instance_title, runner_state, runner_status};
use super::*;
use aura_ui::events::{CheckView, MergeLiveView, PulseView, StageView, QUIET_AFTER};

/// A queue with `q830` of RUS271's PR #424 under test since `started`
/// (Unix seconds), in its test step, last heard at `heard`, and one
/// merge waiting.
fn testing(started: i64, heard: i64) -> MergeQueueView {
    let at = chrono::DateTime::from_timestamp(started, 0).unwrap_or_default();
    let mut queue = view(&[MergeStateView::Queued]);
    queue.entries.push(MergeEntryView {
        id: "q830".to_string(),
        agent: Some("RUS271".to_string()),
        pr: Some("https://github.com/o/r/pull/424".to_string()),
        started_at: Some(at.to_rfc3339()),
        ..entry(MergeStateView::Running)
    });
    queue.live.push(MergeLiveView {
        id: "q830".to_string(),
        running: true,
        started: Some(started),
        heard: Some(heard),
        stages: vec![StageView {
            stage: "test".to_string(),
            started: Some(started),
            ..StageView::default()
        }],
        ..MergeLiveView::default()
    });
    queue
}

#[test]
fn a_queue_on_this_computer_says_so_with_what_waits() {
    use MergeStateView::{Merged, Queued};
    let status = runner_status(&view(&[Queued, Queued, Merged]), None, 0);
    assert_eq!(status.title, "On this computer · 2 queued");
    assert!(!status.busy);
    assert_eq!(status.error, None);
    let idle = runner_status(&view(&[Merged]), None, 0);
    assert_eq!(idle.title, "On this computer");
}

#[test]
fn a_merge_under_test_is_named_with_its_owner_pr_step_and_start() {
    let started = 1_700_000_000;
    let since = chrono::DateTime::from_timestamp(started, 0)
        .unwrap_or_default()
        .with_timezone(&chrono::Local)
        .format("%H:%M")
        .to_string();
    let status = runner_status(&testing(started, started), None, started + 60);
    assert_eq!(
        status.title,
        format!("q830 · RUS271 #424 · test 1 min · since {since} · 1 queued")
    );
    assert!(status.busy);
    assert_eq!(status.error, None);

    let mut batch = testing(started, started);
    batch.entries.push(MergeEntryView {
        id: "q831".to_string(),
        started_at: batch.entries[1].started_at.clone(),
        ..entry(MergeStateView::Running)
    });
    let status = runner_status(&batch, None, started + 60);
    assert_eq!(
        status.title,
        format!("batch of 2 · test 1 min · since {since} · 1 queued")
    );
}

/// [`testing`], its test step usually taking `usual` seconds.
fn testing_usually(started: i64, usual: i64) -> MergeQueueView {
    let mut queue = testing(started, started);
    queue.live[0].stages[0].usual = Some(usual);
    queue
}

#[test]
fn a_step_says_how_long_it_ran_of_its_usual_time_and_its_tests() {
    let started = 1_700_000_000;
    let usual = 12 * 60;
    let status = runner_status(&testing_usually(started, usual), None, started + 11 * 60);
    assert!(
        status.title.contains("· test 11 of ~12 min ·"),
        "{}",
        status.title
    );

    let mut counting = testing_usually(started, usual);
    counting.live[0].tests = Some((340, 900));
    let status = runner_status(&counting, None, started + 4 * 60);
    assert!(
        status
            .title
            .contains("· test 4 of ~12 min · 340/900 tests ·"),
        "{}",
        status.title
    );

    let status = runner_status(&testing_usually(started, usual), None, started + 14 * 60);
    assert!(
        status.title.contains("· test 14 min, usual 12 ·"),
        "{}",
        status.title
    );
}

#[test]
fn a_merge_silent_past_the_stuck_time_shows_in_red() {
    let started = 1_700_000_000;
    let quiet = runner_status(&testing(started, started), None, started + QUIET_AFTER);
    assert_eq!(quiet.error, None, "quiet is not stuck yet");
    let stuck = runner_status(&testing(started, started), None, started + 12 * 60);
    assert_eq!(
        stuck.error.as_deref(),
        Some("q830: no word from the run for 12 min")
    );
}

#[test]
fn silence_with_no_heartbeat_is_not_stuck_while_the_step_is_within_its_usual_time() {
    let started = 1_700_000_000;
    let usual = 12 * 60;
    let within = runner_status(&testing_usually(started, usual), None, started + 17 * 60);
    assert_eq!(
        within.error, None,
        "17 min of a usual 12: not yet half again"
    );
    assert_eq!(
        runner_state(None, &testing_usually(started, usual), started + 17 * 60).0,
        InstanceState::Running
    );
    let past = runner_status(&testing_usually(started, usual), None, started + 19 * 60);
    assert_eq!(
        past.error.as_deref(),
        Some("q830: no word from the run for 19 min; test is past its usual 12 min")
    );
}

#[test]
fn a_silent_merge_is_red_only_when_its_heartbeat_says_its_check_hangs() {
    let started = 1_700_000_000;
    let now = started + 17 * 60;
    let beating = |idle_secs: u64| {
        let mut queue = testing(started, started);
        queue.live[0].pulse = Some(PulseView {
            at: now - 5,
            every: 15,
            check: Some(CheckView {
                alive: Some(true),
                idle_secs,
                ..CheckView::default()
            }),
            waiting: None,
        });
        queue
    };
    let working = runner_status(&beating(0), None, now);
    assert_eq!(working.error, None, "17 min silent but working");
    let hung = runner_status(&beating(7 * 60), None, now);
    assert_eq!(hung.error.as_deref(), Some("q830: idle 7 min, likely hung"));
}

#[test]
fn a_runner_that_cant_be_reached_or_a_broken_target_shows_in_red() {
    let says = RunnerSays {
        title: "Waiting on aura-queue-1".to_string(),
        error: Some("aura-queue-1 can't be reached; merges wait".to_string()),
        busy: false,
    };
    let status = runner_status(&view(&[MergeStateView::Queued]), Some(&says), 0);
    assert_eq!(status.title, "Waiting on aura-queue-1 · 1 queued");
    assert_eq!(status.error, says.error);
    let mut broken = view(&[]);
    broken.broken = Some("tests fail".to_string());
    let status = runner_status(&broken, Some(&says), 0);
    assert_eq!(status.error.as_deref(), Some("main is broken: tests fail"));
}

#[test]
fn a_held_queue_says_who_held_it() {
    let mut held = view(&[MergeStateView::Queued]);
    held.paused = Some("by you".to_string());
    let status = runner_status(&held, None, 0);
    assert_eq!(status.title, "Held: by you · 1 queued");
}

#[test]
fn each_runner_state_maps_to_an_instance_state_and_place() {
    use InstanceState::{Idle, Running, Stopped, Stuck};
    let cloud = || InstancePlace::Cloud {
        machine: "aura-queue-1".to_string(),
    };
    let local = InstancePlace::Local;
    let cases = [
        (RunnerState::Starting, Running, cloud()),
        (RunnerState::Landing, Running, cloud()),
        (RunnerState::Idle, Idle, cloud()),
        (RunnerState::Hibernated, Idle, cloud()),
        (RunnerState::Unreachable, Stuck, cloud()),
        (RunnerState::StartFailed, Stuck, cloud()),
        (RunnerState::HandingBack, Idle, local.clone()),
        (RunnerState::Stopped, Stopped, local.clone()),
    ];
    for (runner, state, place) in cases {
        let found = runner_state(Some(&facts(runner)), &view(&[]), 0);
        assert_eq!(found, (state, place), "{runner:?}");
    }
    let troubled = RunnerFacts {
        trouble: true,
        ..facts(RunnerState::Idle)
    };
    assert_eq!(runner_state(Some(&troubled), &view(&[]), 0).0, Stuck);
    let unstarted = RunnerFacts {
        machine: None,
        ..facts(RunnerState::Starting)
    };
    assert_eq!(runner_state(Some(&unstarted), &view(&[]), 0).1, local);
}

#[test]
fn a_queue_on_this_computer_runs_while_merges_do_and_sticks_on_a_silent_run() {
    let started = 1_700_000_000;
    let local = InstancePlace::Local;
    assert_eq!(
        runner_state(None, &view(&[MergeStateView::Queued]), started),
        (InstanceState::Idle, local.clone())
    );
    assert_eq!(
        runner_state(None, &testing(started, started), started + 60),
        (InstanceState::Running, local.clone())
    );
    assert_eq!(
        runner_state(None, &testing(started, started), started + 12 * 60),
        (InstanceState::Stuck, local)
    );
}

/// Facts of a runner in `state` whose hook says `title`.
fn saying(state: RunnerState, title: &str) -> RunnerFacts {
    let mut facts = facts(state);
    facts.says.title = title.to_string();
    facts
}

#[test]
fn an_instance_leaves_out_a_runner_that_is_only_up_or_starting() {
    use RunnerState::{Hibernated, Idle, Landing, Starting};
    let asleep = "aura-queue-1 asleep until the next push";
    let cases = [
        ("idle", Some((Idle, "Ready on aura-queue-1")), 0, ""),
        (
            "starting",
            Some((Starting, "Starting its cloud runner")),
            0,
            "",
        ),
        (
            "idle, waiting",
            Some((Idle, "Ready on aura-queue-1")),
            1,
            "1 queued",
        ),
        (
            "landing",
            Some((Landing, "Landing on aura-queue-1")),
            0,
            "Landing on aura-queue-1",
        ),
        ("asleep", Some((Hibernated, asleep)), 0, asleep),
        ("this computer", None, 2, "On this computer · 2 queued"),
    ];
    for (name, says, queued, title) in cases {
        let queue = view(&vec![MergeStateView::Queued; queued]);
        let facts = says.map(|(state, says)| saying(state, says));
        assert_eq!(instance_title(&queue, facts.as_ref(), 0), title, "{name}");
    }
}

#[test]
fn an_instance_still_says_trouble_a_hold_and_merges_under_test() {
    let idle = facts(RunnerState::Idle);
    let troubled = RunnerFacts {
        trouble: true,
        ..saying(RunnerState::Idle, "Starting aura-queue-1 afresh")
    };
    let title = instance_title(&view(&[]), Some(&troubled), 0);
    assert_eq!(title, "Starting aura-queue-1 afresh");
    let mut held = view(&[MergeStateView::Queued]);
    held.paused = Some("by you".to_string());
    let title = instance_title(&held, Some(&idle), 0);
    assert_eq!(title, "Held: by you · 1 queued");
    let started = 1_700_000_000;
    let title = instance_title(&testing(started, started), Some(&idle), started);
    assert!(title.starts_with("q830 · RUS271 #424 · test"), "{title}");
}
