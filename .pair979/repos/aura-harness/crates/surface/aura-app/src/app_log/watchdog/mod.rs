//! The freeze watchdog: a thread of its own, outside tokio, that notices
//! when the app stops moving — the event loop stuck on one event, the
//! loop not handling anything for minutes (its sweep comes every minute),
//! or the runtime's heartbeat task not running — and says so in the swarm
//! journal, with what each thread waits on in the kernel, so a frozen
//! night shows where it froze. Under a supervisor it also writes the
//! app's beat ([`beat`]), which the supervisor checks on its own.
//!
//! # Invariants
//!
//! - It writes only to the swarm journal and the beat, never through
//!   `tracing`: what froze may be the log's own writer.
//! - One `stall` record when a stall is first seen, one again every
//!   [`REPEAT`] while it lasts, and one `stall_end` once it is over.
//! - Under the desktop's supervisor (`AURA_SUPERVISED` set), a stall that
//!   lasts [`RESTART_AFTER`] ends the process with [`FROZE_EXIT`] (or a
//!   SIGKILL, if exiting hangs) after a `stall_restart` record, and the
//!   supervisor starts the app again; unsupervised, a stall is only
//!   written.
//! - Once the app quits ([`quitting`]) a stall never ends it for a
//!   freeze: a quit the user asked for must not come back. A quit still
//!   going after [`QUIT_OVERDUE`] kills the process instead, supervised
//!   or not, so it can't hold the database lock for long.
//! - Ending the process never waits on a journal: the SIGKILL that backs
//!   it up is armed before anything is written.

mod beat;
pub mod systemd;

use super::supervision::{self, Phase, FREEZE_LIMIT, QUIT_OVERDUE, WATCHDOG_LEAD};
use super::swarm;
use serde_json::json;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Mutex, PoisonError};
use std::time::{Duration, Instant};

/// How often the watchdog looks.
const TICK: Duration = Duration::from_secs(5);
/// An event, or the runtime's heartbeat, stuck this long is a stall.
const STALL_AFTER: Duration = Duration::from_secs(60);
/// The loop handling nothing for this long is a stall.
const IDLE_AFTER: Duration = Duration::from_secs(180);
/// How often a stall that goes on is written again.
const REPEAT: Duration = Duration::from_secs(5 * 60);
/// A stall this long ends a supervised app, to be started again: before
/// its supervisor's own limit, so the app says where it froze.
const RESTART_AFTER: Duration = FREEZE_LIMIT.saturating_sub(WATCHDOG_LEAD);
/// How long the process gets to exit before it is killed.
const EXIT_GRACE: Duration = Duration::from_secs(10);
/// How long a last record may take before the process is killed anyway.
const RECORD_GRACE: Duration = Duration::from_secs(2);

/// The exit code of an app the watchdog ended for freezing; its
/// supervisor starts it again.
pub const FROZE_EXIT: i32 = 75;

/// Set in the environment of an app its supervisor started.
pub const SUPERVISED: &str = "AURA_SUPERVISED";
/// How many times the supervisor started the app again, in the
/// environment of an app it started.
pub const RESTARTS: &str = "AURA_SUPERVISOR_RESTARTS";
/// How the app's last run ended (`froze`, `crashed (signal 11)`), set by
/// the supervisor once it has started the app again.
pub const LAST_END: &str = "AURA_SUPERVISOR_LAST_END";
/// When the supervisor last started the app again, in Unix milliseconds.
pub const RESTARTED_AT: &str = "AURA_SUPERVISOR_RESTARTED_AT";
/// When the supervisor itself started, in Unix milliseconds: the same for
/// every app it starts.
pub const STARTED_AT: &str = "AURA_SUPERVISOR_STARTED_AT";

/// When the runtime's heartbeat task last ran.
static BEAT: Mutex<Option<Instant>> = Mutex::new(None);

/// When the app began to quit, once it has.
static QUIT: Mutex<Option<Instant>> = Mutex::new(None);

static STARTED: AtomicBool = AtomicBool::new(false);

/// What a look found stuck.
#[derive(Debug, Clone, PartialEq, Eq)]
struct Stall {
    /// `event_loop` (on an event), `event_loop_idle` or `runtime`
    what: &'static str,
    /// The event's kind, for `event_loop`
    kind: Option<&'static str>,
    /// For how long
    stuck: Duration,
}

/// What the watchdog does after a look.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Act {
    /// Nothing but its records
    Watch,
    /// End the frozen app with [`FROZE_EXIT`], to be started again
    Restart,
    /// Kill the app, whose quit is overdue
    KillQuit,
}

/// Start the watchdog and the runtime's heartbeat task; once per process.
/// Called from inside the tokio runtime.
pub(crate) fn start() {
    if STARTED.swap(true, Ordering::SeqCst) {
        return;
    }
    heartbeat();
    beat::running();
    tokio::spawn(async {
        loop {
            heartbeat();
            tokio::time::sleep(Duration::from_secs(1)).await;
        }
    });
    let spawned = std::thread::Builder::new()
        .name("aura-watchdog".to_string())
        .spawn(watch);
    if spawned.is_err() {
        swarm::record(
            "watchdog_failed",
            json!({"why": "could not start its thread"}),
        );
    }
}

/// The app has begun to start: its supervisor gives it time until its
/// watchdog runs. Called first thing, so an app started again in place
/// of a restarting one (`exec`) is not taken for a hung restart.
pub fn starting() {
    beat::enter(Phase::Starting);
}

/// The app has begun to quit, for a restart (`restart`, the power menu's)
/// or for good. From now on a stall never ends it as frozen, its
/// supervisor reads it as a quit (or a restart), and a quit still going
/// after [`QUIT_OVERDUE`] kills it. The first call counts.
pub fn quitting(restart: bool) {
    {
        let mut quit = QUIT.lock().unwrap_or_else(PoisonError::into_inner);
        if quit.is_some() {
            return;
        }
        *quit = Some(Instant::now());
    }
    beat::enter(if restart {
        Phase::Restarting
    } else {
        Phase::Quitting
    });
}

fn quitting_for() -> Option<Duration> {
    QUIT.lock()
        .unwrap_or_else(PoisonError::into_inner)
        .map(|at| at.elapsed())
}

fn heartbeat() {
    *BEAT.lock().unwrap_or_else(PoisonError::into_inner) = Some(Instant::now());
}

fn heartbeat_age() -> Duration {
    BEAT.lock()
        .unwrap_or_else(PoisonError::into_inner)
        .map_or(Duration::ZERO, |at| at.elapsed())
}

fn watch() {
    let supervised = std::env::var_os(SUPERVISED).is_some();
    let mut open: Option<(Stall, Instant)> = None;
    loop {
        std::thread::sleep(TICK);
        let (in_flight, last_end) = swarm::loop_state();
        let found = diagnose(in_flight, last_end, heartbeat_age());
        beat::tick(found.as_ref().map_or(Duration::ZERO, |stall| stall.stuck));
        systemd::tick(found.is_none());
        let quit = quitting_for();
        match (decide(found.as_ref(), supervised, quit), &found) {
            (Act::Restart, Some(stall)) => restart(stall),
            (Act::KillQuit, _) => kill_quit(quit.unwrap_or_default()),
            _ => {}
        }
        open = written(found, open);
    }
}

/// Write what a look `found`, given the stall `open` so far; the stall
/// open now.
fn written(found: Option<Stall>, open: Option<(Stall, Instant)>) -> Option<(Stall, Instant)> {
    match (found, open) {
        (Some(stall), None) => {
            write_stall(&stall, false);
            Some((stall, Instant::now()))
        }
        (Some(stall), Some((_, written))) if written.elapsed() >= REPEAT => {
            write_stall(&stall, true);
            Some((stall, Instant::now()))
        }
        (Some(stall), Some((_, written))) => Some((stall, written)),
        (None, Some((last, _))) => {
            swarm::record(
                "stall_end",
                json!({
                    "what": last.what,
                    "kind": last.kind,
                    "lasted_s": (last.stuck + TICK).as_secs(),
                }),
            );
            None
        }
        (None, None) => None,
    }
}

/// What to do about `stall` in an app `supervised` or not, quitting for
/// `quitting_for` (`None` while it isn't).
fn decide(stall: Option<&Stall>, supervised: bool, quitting_for: Option<Duration>) -> Act {
    match quitting_for {
        Some(quitting) if quitting >= QUIT_OVERDUE => Act::KillQuit,
        Some(_) => Act::Watch,
        None if supervised && stall.is_some_and(|stall| stall.stuck >= RESTART_AFTER) => {
            Act::Restart
        }
        None => Act::Watch,
    }
}

/// What is stuck, given the loop's event under way and how long ago it
/// last finished one, and how long ago the runtime's heartbeat ran.
fn diagnose(
    in_flight: Option<(&'static str, Duration)>,
    last_end: Option<Duration>,
    heartbeat_age: Duration,
) -> Option<Stall> {
    if heartbeat_age >= STALL_AFTER {
        return Some(Stall {
            what: "runtime",
            kind: in_flight.map(|(kind, _)| kind),
            stuck: heartbeat_age,
        });
    }
    match (in_flight, last_end) {
        (Some((kind, stuck)), _) if stuck >= STALL_AFTER => Some(Stall {
            what: "event_loop",
            kind: Some(kind),
            stuck,
        }),
        (None, Some(idle)) if idle >= IDLE_AFTER => Some(Stall {
            what: "event_loop_idle",
            kind: None,
            stuck: idle,
        }),
        _ => None,
    }
}

/// End this frozen process for its supervisor to start again. An exit
/// handler may itself wait on what froze, so a SIGKILL follows if the
/// exit hasn't ended it within [`EXIT_GRACE`]; the beat says `froze`
/// first, so the supervisor starts it again however it ends.
fn restart(stall: &Stall) -> ! {
    beat::enter(Phase::Froze);
    kill_after(EXIT_GRACE);
    swarm::record(
        "stall_restart",
        json!({
            "what": stall.what,
            "kind": stall.kind,
            "stuck_s": stall.stuck.as_secs(),
            "exit": FROZE_EXIT,
            "threads": supervision::threads_of(None),
        }),
    );
    std::process::exit(FROZE_EXIT)
}

/// Kill this process, whose quit has gone on for `quit`: a `quit_overdue`
/// record first, if it can be written within [`RECORD_GRACE`].
fn kill_quit(quit: Duration) -> ! {
    kill_after(RECORD_GRACE);
    swarm::record(
        "quit_overdue",
        json!({
            "quit_s": quit.as_secs(),
            "threads": supervision::threads_of(None),
        }),
    );
    kill_self()
}

/// SIGKILL this process `after` from now, on a thread of its own.
fn kill_after(after: Duration) {
    let _ = std::thread::Builder::new()
        .name("aura-watchdog-kill".to_string())
        .spawn(move || {
            std::thread::sleep(after);
            kill_self();
        });
}

fn kill_self() -> ! {
    #[cfg(unix)]
    let _ = rustix::process::kill_process(rustix::process::getpid(), rustix::process::Signal::KILL);
    std::process::abort()
}

fn write_stall(stall: &Stall, still: bool) {
    swarm::record(
        "stall",
        json!({
            "what": stall.what,
            "kind": stall.kind,
            "stuck_s": stall.stuck.as_secs(),
            "still": still,
            "stderr_dropped": super::stderr::dropped(),
            "threads": supervision::threads_of(None),
        }),
    );
}

#[cfg(test)]
mod tests;
