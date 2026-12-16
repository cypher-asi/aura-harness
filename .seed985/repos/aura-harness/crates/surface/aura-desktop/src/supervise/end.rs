//! How a supervised app ended, and whether it is started again.

use super::health::Health;
use aura_app::app_log::supervision::Phase;
use aura_app::app_log::watchdog::FROZE_EXIT;
use std::time::Duration;

/// How a child ended, as far as starting it again goes.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum End {
    /// Closed, or stopped by someone: the supervisor ends too
    Quit,
    /// Crashed, froze or restarting: started again
    Crash,
    /// Ended as it started: not started again
    Failed,
}

/// Everything known of how one run of the app ended.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub(crate) struct Ending {
    /// Its exit code, when it exited
    pub(crate) code: Option<i32>,
    /// The signal that killed it, when one did
    pub(crate) signal: Option<i32>,
    /// Whether the supervisor was asked to stop, and passed it on
    pub(crate) asked: bool,
    /// How long it ran
    pub(crate) ran: Duration,
    /// The phase its last beat said
    pub(crate) phase: Option<Phase>,
    /// Why the supervisor killed it, when it did
    pub(crate) killed: Option<Health>,
}

impl Ending {
    /// A quit the user asked for, however the process then ended: it is
    /// never started again.
    fn is_quit_asked(&self) -> bool {
        self.asked
            || self.phase == Some(Phase::Quitting)
            || self.killed == Some(Health::QuitOverdue)
    }

    /// Froze, hung or restarting: started again whatever its exit says.
    fn is_restart_due(&self) -> bool {
        matches!(self.phase, Some(Phase::Froze | Phase::Restarting))
            || matches!(
                self.killed,
                Some(Health::Frozen | Health::ExitHung | Health::RestartOverdue)
            )
            || self.code == Some(FROZE_EXIT)
    }
}

/// How `ending` ended, given that a child ending sooner than `settle`
/// after its start failed to start. In order: a quit asked for (a stop
/// passed on, a `quitting` beat, a kill for an overdue quit) is a quit
/// whatever the exit says; a freeze or a restart is started again; exit
/// 0 or a stop signal is a quit; the rest is a crash, or a failed start.
pub(crate) fn end_of(ending: &Ending, settle: Duration) -> End {
    if ending.is_quit_asked() {
        End::Quit
    } else if ending.is_restart_due() {
        End::Crash
    } else if ending.code == Some(0) || ending.signal.is_some_and(is_stop) {
        End::Quit
    } else if ending.ran >= settle {
        End::Crash
    } else {
        End::Failed
    }
}

/// How a crashed child ended, as its supervisor member says it: "after it
/// froze", "after it panicked".
pub(crate) fn how_it_ended(ending: &Ending) -> String {
    let by_supervisor = match ending.killed {
        Some(Health::Frozen) => Some("froze; ended by its supervisor"),
        Some(Health::ExitHung) => Some("froze and hung exiting; ended by its supervisor"),
        Some(Health::RestartOverdue) => Some("hung restarting; ended by its supervisor"),
        Some(Health::QuitOverdue) => Some("hung quitting; ended by its supervisor"),
        Some(Health::Fine) | None => None,
    };
    if let Some(how) = by_supervisor {
        return how.to_string();
    }
    match (ending.phase, ending.code, ending.signal) {
        (Some(Phase::Restarting), _, _) => "was restarting".to_string(),
        (Some(Phase::Froze), _, _) | (_, Some(FROZE_EXIT), _) => "froze".to_string(),
        (_, Some(101), _) => "panicked".to_string(),
        (_, Some(code), _) => format!("exited with {code}"),
        (_, None, Some(9)) => "was killed (out of memory?)".to_string(),
        (_, None, Some(signal)) => format!("crashed (signal {signal})"),
        (_, None, None) => "ended".to_string(),
    }
}

/// The exit code that passes on how a child ended: its own, or 128 plus
/// the signal that killed it, as a shell has it.
pub(crate) fn passed(code: Option<i32>, signal: Option<i32>) -> u8 {
    let code = code.unwrap_or_else(|| 128 + signal.unwrap_or(0));
    u8::try_from(code).unwrap_or(1)
}

/// Whether `signal` asks a process to stop: SIGHUP, SIGINT or SIGTERM.
fn is_stop(signal: i32) -> bool {
    // The same numbers on every Unix.
    [1, 2, 15].contains(&signal)
}

#[cfg(test)]
mod tests;
