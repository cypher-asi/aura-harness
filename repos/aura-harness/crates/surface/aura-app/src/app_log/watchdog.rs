//! The freeze watchdog: a thread of its own, outside tokio, that notices
//! when the app stops moving — the event loop stuck on one event, the
//! loop not handling anything for minutes (its sweep comes every minute),
//! or the runtime's heartbeat task not running — and says so in the swarm
//! journal, with what each thread waits on in the kernel, so a frozen
//! night shows where it froze.
//!
//! # Invariants
//!
//! - It writes only to the swarm journal, never through `tracing`: what
//!   froze may be the log's own writer.
//! - One `stall` record when a stall is first seen, one again every
//!   [`REPEAT`] while it lasts, and one `stall_end` once it is over.
//! - Under the desktop's supervisor (`AURA_SUPERVISED` set), a stall that
//!   lasts [`RESTART_AFTER`] ends the process with [`FROZE_EXIT`] (or a
//!   SIGKILL, if exiting hangs) after a `stall_restart` record, and the
//!   supervisor starts the app again; unsupervised, a stall is only
//!   written.

use super::swarm;
use serde_json::{json, Value};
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
/// A stall this long ends a supervised app, to be started again.
const RESTART_AFTER: Duration = Duration::from_secs(5 * 60);
/// How long the process gets to exit before it is killed.
const EXIT_GRACE: Duration = Duration::from_secs(10);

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

/// Start the watchdog and the runtime's heartbeat task; once per process.
/// Called from inside the tokio runtime.
pub(crate) fn start() {
    if STARTED.swap(true, Ordering::SeqCst) {
        return;
    }
    beat();
    tokio::spawn(async {
        loop {
            beat();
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

fn beat() {
    *BEAT.lock().unwrap_or_else(PoisonError::into_inner) = Some(Instant::now());
}

fn beat_age() -> Duration {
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
        let found = diagnose(in_flight, last_end, beat_age());
        if let Some(stall) = found
            .as_ref()
            .filter(|stall| supervised && stall.stuck >= RESTART_AFTER)
        {
            restart(stall);
        }
        open = match (found, open) {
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
        };
    }
}

/// What is stuck, given the loop's event under way and how long ago it
/// last finished one, and how long ago the runtime's heartbeat ran.
fn diagnose(
    in_flight: Option<(&'static str, Duration)>,
    last_end: Option<Duration>,
    beat_age: Duration,
) -> Option<Stall> {
    if beat_age >= STALL_AFTER {
        return Some(Stall {
            what: "runtime",
            kind: in_flight.map(|(kind, _)| kind),
            stuck: beat_age,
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
/// exit hasn't ended it within [`EXIT_GRACE`].
fn restart(stall: &Stall) -> ! {
    swarm::record(
        "stall_restart",
        json!({
            "what": stall.what,
            "kind": stall.kind,
            "stuck_s": stall.stuck.as_secs(),
            "exit": FROZE_EXIT,
            "threads": threads(),
        }),
    );
    #[cfg(unix)]
    let _ = std::thread::Builder::new()
        .name("aura-watchdog-kill".to_string())
        .spawn(|| {
            std::thread::sleep(EXIT_GRACE);
            let _ = rustix::process::kill_process(
                rustix::process::getpid(),
                rustix::process::Signal::KILL,
            );
        });
    std::process::exit(FROZE_EXIT)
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
            "threads": threads(),
        }),
    );
}

/// This process's threads, grouped by name, state and the kernel function
/// each waits in (`wchan`): `pipe_write` or `n_tty_write` on a stuck
/// terminal, `futex_wait_queue` on a lock. Linux only; `null` elsewhere.
fn threads() -> Value {
    let Ok(tasks) = std::fs::read_dir("/proc/self/task") else {
        return Value::Null;
    };
    let mut groups: std::collections::BTreeMap<(String, String, String), u32> =
        std::collections::BTreeMap::new();
    for task in tasks.flatten() {
        let dir = task.path();
        let read = |name: &str| {
            std::fs::read_to_string(dir.join(name))
                .map(|text| text.trim().to_string())
                .unwrap_or_default()
        };
        let state = thread_state(&read("stat")).unwrap_or('?').to_string();
        *groups
            .entry((read("comm"), state, read("wchan")))
            .or_default() += 1;
    }
    let mut out: Vec<Value> = groups
        .into_iter()
        .map(|((comm, state, wchan), n)| json!({"comm": comm, "state": state, "wchan": wchan, "n": n}))
        .collect();
    out.sort_by_key(|group| std::cmp::Reverse(group["n"].as_u64().unwrap_or(0)));
    Value::Array(out)
}

/// The state letter of a `/proc/<pid>/task/<tid>/stat` line: after the
/// name in brackets, which may itself hold spaces and brackets.
fn thread_state(stat: &str) -> Option<char> {
    let (_, rest) = stat.rsplit_once(')')?;
    rest.trim_start().chars().next()
}

#[cfg(test)]
mod tests {
    use super::*;

    const S: fn(u64) -> Duration = Duration::from_secs;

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
    fn a_threads_state_is_read_past_its_bracketed_name() {
        assert_eq!(thread_state("42 (aura) S 1 2 3"), Some('S'));
        assert_eq!(thread_state("43 (tokio (w) x) D 1"), Some('D'));
        assert_eq!(thread_state("garbage"), None);
    }

    #[cfg(target_os = "linux")]
    #[test]
    fn this_processs_threads_are_listed_with_their_states() {
        let threads = threads();
        let groups = threads.as_array().expect("an array on Linux");
        assert!(!groups.is_empty());
        assert!(groups.iter().all(|group| group["n"].as_u64() >= Some(1)));
        assert!(
            groups.iter().any(|group| group["state"] == "R"),
            "{threads}"
        );
    }
}
