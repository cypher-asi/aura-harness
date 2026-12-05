use super::*;

const S: fn(u64) -> Duration = Duration::from_secs;
const SETTLE: Duration = Duration::from_secs(20);

fn ended(code: Option<i32>, signal: Option<i32>, ran: u64) -> Ending {
    Ending {
        code,
        signal,
        ran: S(ran),
        ..Ending::default()
    }
}

fn end(ending: &Ending) -> End {
    end_of(ending, SETTLE)
}

#[test]
fn a_window_closed_or_a_stop_asked_ends_the_supervisor_too() {
    assert_eq!(end(&ended(Some(0), None, 3600)), End::Quit);
    let asked = Ending {
        asked: true,
        ..ended(Some(1), None, 3600)
    };
    assert_eq!(end(&asked), End::Quit);
    assert_eq!(end(&ended(None, Some(15), 3600)), End::Quit, "SIGTERM");
    assert_eq!(end(&ended(None, Some(2), 3600)), End::Quit, "SIGINT");
}

#[test]
fn a_crash_a_kill_or_a_freeze_is_started_again() {
    assert_eq!(end(&ended(Some(101), None, 600)), End::Crash, "a panic");
    assert_eq!(end(&ended(None, Some(9), 600)), End::Crash, "OOM killer");
    assert_eq!(end(&ended(None, Some(11), 600)), End::Crash, "SIGSEGV");
    assert_eq!(end(&ended(Some(FROZE_EXIT), None, 5)), End::Crash);
}

#[test]
fn an_app_that_ends_as_it_starts_is_not_started_again() {
    assert_eq!(end(&ended(Some(1), None, 2)), End::Failed);
    assert_eq!(end(&ended(None, Some(6), 2)), End::Failed);
}

#[test]
fn a_quit_the_user_asked_for_is_never_started_again_however_it_ends() {
    for (code, signal) in [(Some(FROZE_EXIT), None), (None, Some(9)), (None, Some(11))] {
        let quitting = Ending {
            phase: Some(Phase::Quitting),
            ..ended(code, signal, 3600)
        };
        assert_eq!(end(&quitting), End::Quit, "{code:?} {signal:?}");
    }
    let overdue = Ending {
        killed: Some(Health::QuitOverdue),
        phase: Some(Phase::Running),
        ..ended(None, Some(9), 3600)
    };
    assert_eq!(end(&overdue), End::Quit);
}

#[test]
fn a_freeze_a_hung_exit_or_a_restart_is_started_again_however_it_ends() {
    let cases = [
        (Some(Phase::Froze), None),
        (Some(Phase::Restarting), None),
        (Some(Phase::Running), Some(Health::Frozen)),
        (Some(Phase::Froze), Some(Health::ExitHung)),
        (Some(Phase::Restarting), Some(Health::RestartOverdue)),
    ];
    for (phase, killed) in cases {
        for (code, signal) in [(Some(0), None), (None, Some(9))] {
            let ending = Ending {
                phase,
                killed,
                ..ended(code, signal, 1)
            };
            assert_eq!(end(&ending), End::Crash, "{phase:?} {killed:?} {code:?}");
        }
    }
}

#[test]
fn how_a_crash_ended_reads_as_its_member_says_it() {
    assert_eq!(how_it_ended(&ended(Some(FROZE_EXIT), None, 9)), "froze");
    assert_eq!(how_it_ended(&ended(Some(101), None, 9)), "panicked");
    assert_eq!(
        how_it_ended(&ended(None, Some(11), 9)),
        "crashed (signal 11)"
    );
    assert!(how_it_ended(&ended(None, Some(9), 9)).contains("out of memory"));
    let frozen = Ending {
        killed: Some(Health::Frozen),
        ..ended(None, Some(9), 9)
    };
    assert_eq!(how_it_ended(&frozen), "froze; ended by its supervisor");
    let restarting = Ending {
        phase: Some(Phase::Restarting),
        ..ended(Some(0), None, 9)
    };
    assert_eq!(how_it_ended(&restarting), "was restarting");
}

#[test]
fn the_exit_passed_on_is_the_childs_or_128_and_its_signal() {
    assert_eq!(passed(Some(3), None), 3);
    assert_eq!(passed(None, Some(9)), 137);
    assert_eq!(passed(Some(300), None), 1);
}
