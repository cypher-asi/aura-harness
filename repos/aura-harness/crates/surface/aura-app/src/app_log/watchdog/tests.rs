use super::*;

const S: fn(u64) -> Duration = Duration::from_secs;

fn stuck(secs: u64) -> Stall {
    Stall {
        what: "event_loop",
        kind: Some("ui event"),
        stuck: S(secs),
    }
}

#[test]
fn a_loop_that_moves_is_no_stall() {
    assert_eq!(diagnose(None, Some(S(30)), S(1)), None);
    assert_eq!(diagnose(Some(("sweep", S(2))), Some(S(1)), S(1)), None);
    assert_eq!(diagnose(None, None, S(1)), None, "not one event yet");
}

#[test]
fn an_event_stuck_a_minute_is_a_stall_of_the_loop() {
    let stall = diagnose(Some(("stall sweep", S(61))), Some(S(62)), S(1)).unwrap();
    assert_eq!(stall.what, "event_loop");
    assert_eq!(stall.kind, Some("stall sweep"));
}

#[test]
fn a_loop_idle_for_minutes_or_a_silent_runtime_is_a_stall() {
    let idle = diagnose(None, Some(S(200)), S(1)).unwrap();
    assert_eq!(idle.what, "event_loop_idle");
    let runtime = diagnose(Some(("ui", S(90))), Some(S(90)), S(90)).unwrap();
    assert_eq!(runtime.what, "runtime");
    assert_eq!(runtime.kind, Some("ui"));
}

#[test]
fn a_supervised_app_frozen_past_its_limit_is_restarted_before_the_supervisors() {
    assert_eq!(RESTART_AFTER, S(270));
    assert_eq!(decide(Some(&stuck(269)), true, None), Act::Watch);
    assert_eq!(decide(Some(&stuck(270)), true, None), Act::Restart);
    assert_eq!(
        decide(Some(&stuck(3600)), false, None),
        Act::Watch,
        "unsupervised, a stall is only written"
    );
    assert_eq!(decide(None, true, None), Act::Watch);
}

#[test]
fn a_quitting_app_is_never_restarted_for_a_freeze_and_an_overdue_quit_is_killed() {
    assert_eq!(
        decide(Some(&stuck(3600)), true, Some(S(5))),
        Act::Watch,
        "a quit the user asked for must not come back"
    );
    assert_eq!(decide(None, true, Some(QUIT_OVERDUE)), Act::KillQuit);
    assert_eq!(
        decide(None, false, Some(S(31))),
        Act::KillQuit,
        "unsupervised too: the database lock is let go"
    );
}
