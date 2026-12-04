//! The merge runner's status and its state as an instance.

use super::super::runner::{runner_state, runner_status};
use super::*;
use aura_ui::events::{MergeLiveView, StageView, QUIET_AFTER};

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
        format!("q830 · RUS271 #424 · test · since {since} · 1 queued")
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
        format!("batch of 2 · test · since {since} · 1 queued")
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
        (RunnerState::Fallback, Idle, local.clone()),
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
