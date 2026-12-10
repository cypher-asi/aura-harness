//! The desktop app under a supervisor. `aura` opening the window runs
//! itself again as a child and stays behind to watch it: a child that
//! crashed (a panic, a fatal signal, the out-of-memory killer), froze, or
//! hung exiting is ended if need be and started again, after a pause that
//! grows with each crash close behind the last. Closing the window,
//! Ctrl+C or a stop asked of the supervisor ends both
//! (`docs/app-supervisor.md`).
//!
//! # Invariants
//!
//! - The supervisor runs no app of its own (no window, runtime, queue or
//!   cloud claim), so one app runs at a time; the child has
//!   `AURA_SUPERVISED` set and supervises nothing.
//! - It watches more than the child's exit: the child's beat in their
//!   run folder (`aura_app::app_log::supervision`) says whether it moves
//!   and whether it is quitting. A running app stuck or silent for
//!   [`Limits::freeze`], a quit or restart past
//!   [`Limits::quit_deadline`] and a watchdog exit hung past
//!   [`Limits::froze_grace`] are ended with SIGKILL ([`health`]).
//! - A quit the user asked for is never started again, however the
//!   process ends ([`end::end_of`]); a freeze or a restart always is.
//! - A child that ends within [`Limits::settle`] of starting, for no
//!   other reason, is not started again: that is a start that fails.
//! - At most [`Limits::max_crashes`] restarts in [`Limits::crash_window`];
//!   past them the supervisor exits as the child did.
//! - Neither process depends on the terminal: the supervisor ignores
//!   SIGHUP, the child takes a session of its own as it starts
//!   ([`leave_terminal`]) with stdin from `/dev/null`, and its output is
//!   relayed by threads that drop what a stuck terminal won't take.
//!   With no controlling terminal, nothing the child runs (ssh asking
//!   for a passphrase) can have job control stop it, and the terminal's
//!   SIGHUP and Ctrl+C reach only the supervisor.
//! - `AURA_SUPERVISE=0` runs the app without one.
//! - Each restart, kill and giving up is a record in the swarm journal
//!   and the supervisor journal (`logs/supervisor.jsonl`); the supervisor
//!   writes nothing else of its own, not even to stderr.

#[cfg_attr(not(unix), allow(dead_code))]
mod crashes;
#[cfg_attr(not(unix), allow(dead_code))]
mod end;
#[cfg_attr(not(unix), allow(dead_code))]
mod health;
#[cfg(target_os = "linux")]
mod takeover;
#[cfg(unix)]
mod unix;

use aura_app::app_log::supervision;
use aura_app::app_log::watchdog::SUPERVISED;
use std::process::ExitCode;
use std::time::Duration;

/// `0` here runs the app without a supervisor.
const SWITCH: &str = "AURA_SUPERVISE";

/// The supervisor's limits: [`Limits::default`] in the app, shorter in
/// tests.
#[derive(Debug, Clone)]
pub(crate) struct Limits {
    /// A child that ends sooner than this after starting failed to start
    pub(crate) settle: Duration,
    /// Restarts allowed within `crash_window`
    pub(crate) max_crashes: usize,
    pub(crate) crash_window: Duration,
    /// The pause before the first restart; it doubles with each crash in
    /// `crash_window`, up to `longest_pause`
    pub(crate) first_pause: Duration,
    pub(crate) longest_pause: Duration,
    /// A running app stuck or silent this long is ended
    pub(crate) freeze: Duration,
    /// A quit or a restart going on this long is ended
    pub(crate) quit_deadline: Duration,
    /// A watchdog exit hung this long is ended
    pub(crate) froze_grace: Duration,
    /// Past this after its SIGKILL, the app is recorded unkillable
    pub(crate) kill_wait: Duration,
    /// How often the child's exit is looked for (it is also heard at
    /// once, through SIGCHLD)
    pub(crate) poll: Duration,
    /// How often the child's beat is checked
    pub(crate) check_every: Duration,
    /// How often the supervisor's status is written
    pub(crate) status_every: Duration,
}

impl Default for Limits {
    fn default() -> Self {
        Self {
            settle: Duration::from_secs(20),
            max_crashes: 5,
            crash_window: Duration::from_secs(10 * 60),
            first_pause: Duration::from_secs(2),
            longest_pause: Duration::from_secs(60),
            freeze: supervision::FREEZE_LIMIT,
            quit_deadline: supervision::QUIT_DEADLINE,
            froze_grace: supervision::FROZE_GRACE,
            kill_wait: supervision::KILL_WAIT,
            poll: Duration::from_millis(250),
            check_every: Duration::from_secs(1),
            status_every: supervision::STATUS_EVERY,
        }
    }
}

/// Run the desktop app as a supervised child and return the exit code to
/// end with, or `None` when this process should run the app itself: it is
/// the child, supervision is off, or no child could be started.
#[must_use]
pub fn parent() -> Option<ExitCode> {
    if std::env::var_os(SUPERVISED).is_some() {
        leave_terminal();
        return None;
    }
    if std::env::var(SWITCH).is_ok_and(|v| v == "0") {
        return None;
    }
    parent_here()
}

#[cfg(unix)]
fn parent_here() -> Option<ExitCode> {
    unix::parent()
}

#[cfg(not(unix))]
fn parent_here() -> Option<ExitCode> {
    None
}

/// As the supervised child: leave the supervisor's terminal for a session
/// of its own. A background process group that touches its terminal is
/// stopped whole, so one git fetch whose ssh asks for a passphrase on
/// `/dev/tty` would freeze the app; with no terminal, that ask fails.
/// It can fail only for a group leader, which the supervisor doesn't
/// make the child; the app then runs on as before.
#[cfg(unix)]
fn leave_terminal() {
    let _ = rustix::process::setsid();
}

#[cfg(not(unix))]
fn leave_terminal() {}
