//! Whether a supervised app that still runs is well, from its beat: the
//! supervisor's own check, which needs nothing of the app but the beat
//! file it writes, so it holds when the app's watchdog can't act (a hung
//! exit, a quit that hangs, a watchdog thread that stopped).

use super::Limits;
use aura_app::app_log::supervision::{millis, AppBeat, Phase};
use std::time::Duration;

/// What the supervisor makes of a running app.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Health {
    /// Moving, starting, or not beating yet
    Fine,
    /// Stuck, or silent, past the freeze limit
    Frozen,
    /// Quitting past the deadline: ended, not started again
    QuitOverdue,
    /// Restarting past the deadline: ended and started again
    RestartOverdue,
    /// Its watchdog ended it for freezing, and the exit hung
    ExitHung,
}

impl Health {
    /// The journal record the supervisor writes as it ends an app for it.
    pub(crate) const fn event(self) -> &'static str {
        match self {
            Self::Fine => "app_fine",
            Self::Frozen => "app_unresponsive",
            Self::QuitOverdue | Self::RestartOverdue => "app_quit_overdue",
            Self::ExitHung => "app_exit_hung",
        }
    }
}

/// What the supervisor sees of its child at one check.
#[derive(Debug, Clone, Copy)]
pub(crate) struct Look<'a> {
    /// The child's pid
    pub(crate) child_pid: u32,
    /// The beat in its run folder, when there is one
    pub(crate) beat: Option<&'a AppBeat>,
    /// How long ago the beat last changed, by the supervisor's clock
    pub(crate) silent: Duration,
    /// How long ago a stop was passed on to it, when one was
    pub(crate) asked_for: Option<Duration>,
}

/// How the app seen in `look` stands, under `limits`. A beat of another
/// process (one before it) is no beat: the check arms at the child's
/// first beat, and an app starting is given its time.
pub(crate) fn health(look: &Look<'_>, limits: &Limits) -> Health {
    if look
        .asked_for
        .is_some_and(|asked| asked >= limits.quit_deadline)
    {
        return Health::QuitOverdue;
    }
    let Some(beat) = look.beat.filter(|beat| beat.pid == look.child_pid) else {
        return Health::Fine;
    };
    let in_phase = millis(beat.phase_ms) + look.silent;
    match beat.phase {
        Phase::Starting => Health::Fine,
        Phase::Running if millis(beat.stuck_ms) + look.silent >= limits.freeze => Health::Frozen,
        Phase::Running => Health::Fine,
        Phase::Quitting if in_phase >= limits.quit_deadline => Health::QuitOverdue,
        Phase::Restarting if in_phase >= limits.quit_deadline => Health::RestartOverdue,
        Phase::Quitting | Phase::Restarting => Health::Fine,
        Phase::Froze if in_phase >= limits.froze_grace => Health::ExitHung,
        Phase::Froze => Health::Fine,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const S: fn(u64) -> Duration = Duration::from_secs;

    fn beat(phase: Phase, stuck_s: u64, phase_s: u64) -> AppBeat {
        AppBeat {
            pid: 7,
            start_ticks: None,
            seq: 1,
            stuck_ms: stuck_s * 1000,
            phase,
            phase_ms: phase_s * 1000,
        }
    }

    fn health_of(beat: &AppBeat, silent: u64) -> Health {
        let look = Look {
            child_pid: 7,
            beat: Some(beat),
            silent: S(silent),
            asked_for: None,
        };
        health(&look, &Limits::default())
    }

    #[test]
    fn a_running_app_is_frozen_once_stuck_and_silent_reach_the_limit() {
        assert_eq!(health_of(&beat(Phase::Running, 0, 9), 10), Health::Fine);
        assert_eq!(health_of(&beat(Phase::Running, 200, 9), 99), Health::Fine);
        assert_eq!(
            health_of(&beat(Phase::Running, 200, 9), 100),
            Health::Frozen
        );
        assert_eq!(
            health_of(&beat(Phase::Running, 0, 9), 300),
            Health::Frozen,
            "a watchdog that stopped writing"
        );
    }

    #[test]
    fn a_quit_a_restart_or_a_froze_exit_that_hangs_is_overdue_past_its_deadline() {
        assert_eq!(health_of(&beat(Phase::Quitting, 0, 30), 9), Health::Fine);
        assert_eq!(
            health_of(&beat(Phase::Quitting, 0, 30), 10),
            Health::QuitOverdue
        );
        assert_eq!(
            health_of(&beat(Phase::Restarting, 0, 40), 0),
            Health::RestartOverdue
        );
        assert_eq!(health_of(&beat(Phase::Froze, 0, 29), 0), Health::Fine);
        assert_eq!(health_of(&beat(Phase::Froze, 0, 29), 1), Health::ExitHung);
    }

    #[test]
    fn a_starting_app_or_another_processs_beat_is_left_alone() {
        assert_eq!(health_of(&beat(Phase::Starting, 0, 0), 3600), Health::Fine);
        let other = AppBeat {
            pid: 8,
            ..beat(Phase::Quitting, 0, 3600)
        };
        assert_eq!(health_of(&other, 3600), Health::Fine);
        let none = Look {
            child_pid: 7,
            beat: None,
            silent: S(3600),
            asked_for: None,
        };
        assert_eq!(health(&none, &Limits::default()), Health::Fine);
    }

    #[test]
    fn a_stop_passed_on_that_the_app_never_acts_on_is_overdue() {
        let look = |asked: u64| Look {
            child_pid: 7,
            beat: None,
            silent: Duration::ZERO,
            asked_for: Some(S(asked)),
        };
        assert_eq!(health(&look(39), &Limits::default()), Health::Fine);
        assert_eq!(health(&look(40), &Limits::default()), Health::QuitOverdue);
    }
}
