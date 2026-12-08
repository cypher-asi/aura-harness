use super::super::{LiveUpdate, MergeLiveView};
use super::*;

/// A merge under test since 0 that last said something at `heard`, with
/// `pulse` its latest heartbeat.
fn run(heard: i64, pulse: Option<PulseView>) -> MergeLiveView {
    MergeLiveView {
        id: "q1381".to_string(),
        running: true,
        started: Some(0),
        heard: Some(heard),
        pulse,
        ..MergeLiveView::default()
    }
}

/// A heartbeat sent at `at` whose check is `alive` and idle `idle` s.
fn beat(at: i64, alive: Option<bool>, idle: u64) -> PulseView {
    PulseView {
        at,
        every: 15,
        check: Some(CheckView {
            command: "bash .aura/queue-check.sh test".to_string(),
            alive,
            idle_secs: idle,
            ..CheckView::default()
        }),
        waiting: None,
    }
}

const NOW: i64 = 17 * 60;

#[test]
fn a_long_silent_check_using_cpu_is_working_never_stuck() {
    let live = run(0, Some(beat(NOW - 5, Some(true), 0)));
    let quiet = live.quiet_at(NOW).unwrap();
    assert_eq!(quiet.state, RunState::Working);
    assert!(!quiet.stuck, "17 minutes silent, but compiling");
    assert_eq!(quiet.label(), "quiet 17 min, working");
    assert_eq!(quiet.state.name(), "working");
}

#[test]
fn an_alive_check_that_stopped_moving_is_idle_then_stuck() {
    let early = run(0, Some(beat(NOW - 5, Some(true), 4 * 60)));
    let idle = early.quiet_at(NOW).unwrap();
    assert_eq!(idle.state, RunState::Idle { secs: 240 });
    assert!(!idle.stuck);
    assert_eq!(idle.label(), "quiet 17 min, idle 4 min");
    let late = run(0, Some(beat(NOW - 5, Some(true), 6 * 60)));
    let hung = late.quiet_at(NOW).unwrap();
    assert!(hung.stuck);
    assert_eq!(hung.label(), "idle 6 min, likely hung");
}

#[test]
fn a_check_whose_processes_are_gone_is_dead_and_stuck_at_once() {
    let live = run(NOW - 30, Some(beat(NOW - 5, Some(false), 0)));
    let quiet = live.quiet_at(NOW).unwrap();
    assert_eq!(quiet.state, RunState::Dead(Death::ProcessesGone));
    assert!(quiet.stuck);
    assert_eq!(quiet.label(), "its check's processes are gone");
}

#[test]
fn a_runner_that_stopped_beating_is_dead() {
    let live = run(0, Some(beat(NOW - 4 * 60, Some(true), 0)));
    let quiet = live.quiet_at(NOW).unwrap();
    assert_eq!(
        quiet.state,
        RunState::Dead(Death::NoHeartbeat { secs: 240 })
    );
    assert!(quiet.stuck);
    assert_eq!(quiet.label(), "no heartbeat for 4 min");
    let on_time = run(0, Some(beat(NOW - 44, Some(true), 0)));
    assert_eq!(
        on_time.state_at(NOW),
        Some(RunState::Working),
        "not late yet"
    );
}

#[test]
fn without_a_heartbeat_silence_alone_decides_as_before() {
    let live = run(0, None);
    let quiet = live.quiet_at(NOW).unwrap();
    assert_eq!(quiet.state, RunState::Quiet);
    assert!(quiet.stuck);
    assert_eq!(quiet.label(), "no word for 17 min");
    let stepping = run(
        0,
        Some(PulseView {
            at: NOW - 5,
            every: 15,
            check: None,
            waiting: None,
        }),
    );
    assert_eq!(
        stepping.state_at(NOW),
        Some(RunState::Quiet),
        "no check to tell"
    );
}

#[test]
fn a_run_that_talks_is_talking_and_a_heartbeat_is_no_word() {
    let mut live = run(NOW - 10, Some(beat(NOW - 5, Some(true), 9 * 60)));
    assert_eq!(live.state_at(NOW), Some(RunState::Talking));
    assert_eq!(live.quiet_at(NOW), None);
    live.apply_at(LiveUpdate::Pulse(beat(NOW + 600, Some(true), 0)), NOW + 600);
    assert_eq!(
        live.heard,
        Some(NOW - 10),
        "a heartbeat isn't the run speaking"
    );
    assert_eq!(live.pulse.as_ref().map(|pulse| pulse.at), Some(NOW + 600));
    assert_eq!(live.state_at(NOW + 600), Some(RunState::Working));
}

#[test]
fn a_quiet_step_waiting_on_github_says_on_what_and_is_not_stuck() {
    let pulse = PulseView {
        at: NOW - 5,
        every: 15,
        check: None,
        waiting: Some(WaitingView {
            what: "GitHub check cargo test on PR #889".to_string(),
            since: NOW - 11 * 60,
        }),
    };
    let waiting = run(0, Some(pulse.clone()));
    assert_eq!(
        waiting.state_at(NOW),
        Some(RunState::Waiting { secs: 11 * 60 })
    );
    let quiet = waiting.quiet_at(NOW).unwrap();
    assert!(!quiet.stuck, "waiting on GitHub is not hung");
    assert_eq!(quiet.label(), "quiet 17 min, waiting 11 min");
    assert_eq!(
        quiet.said(Some(&pulse)),
        "quiet 17 min, waiting 11 min on GitHub check cargo test on PR #889"
    );
    assert_eq!(RunState::Waiting { secs: 0 }.name(), "waiting");
}
