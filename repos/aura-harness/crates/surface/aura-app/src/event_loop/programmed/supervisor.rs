//! The desktop app's supervisor as a programmed agent's instance: what
//! it told this run of the app as it started it (its environment),
//! whether it still runs (its status in the run folder, and whether it
//! is still this process's parent), and what it did lately, from its own
//! journal (`logs/supervisor.jsonl` and its rotated files).
//!
//! There is an instance only when a supervisor started this run: the
//! terminal app, and the desktop app with `AURA_SUPERVISE=0`, have none.
//!
//! # Invariants
//!
//! - It never says a supervisor watches when it can tell one doesn't: a
//!   parent that is no longer the supervisor is `Dead`, a status that
//!   stopped changing for [`STALE_AFTER`] by this app's clock is `Stale`.
//! - RECENT reads across the journal's rotations, newest file first, so
//!   a record just before a rotation is not lost.

use crate::app_log::supervision::{self, SupervisorStatus};
use crate::app_log::watchdog::{LAST_END, RESTARTED_AT, RESTARTS, STARTED_AT, SUPERVISED};
use aura_ui::events::InstanceEvent;
use std::io::{Read, Seek, SeekFrom};
use std::path::{Path, PathBuf};
use std::sync::OnceLock;
use std::time::Duration;

/// The most of each journal file read for the supervisor's records: the
/// whole of one, as they rotate at 256 KiB.
const TAIL_BYTES: u64 = 256 * 1024;
/// Records its RECENT keeps.
pub(super) const RECENT: usize = 10;
/// A supervisor whose status hasn't changed this long is stale: it
/// writes one every 5 seconds.
pub(crate) const STALE_AFTER: Duration = Duration::from_secs(30);

/// What the supervisor told this run of the app as it started it.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub(crate) struct Supervisor {
    /// Whether a supervisor started it
    pub(crate) on: bool,
    /// How many times it started the app again
    pub(crate) restarts: u32,
    /// How the run before this one ended, and when this one began, in
    /// Unix milliseconds
    pub(crate) last: Option<(String, u64)>,
    /// When the supervisor itself started, in Unix milliseconds
    pub(crate) started_ms: Option<u64>,
    /// Its run folder and pid, when it is one that writes its status
    pub(crate) run: Option<(PathBuf, u32)>,
}

/// Whether the supervisor still watches this app.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub(crate) enum Liveness {
    /// It runs and checks on the app
    #[default]
    Watching,
    /// Its status stopped changing (`silent_s` ago), or there is none
    Stale { silent_s: Option<u64> },
    /// It ended: this app is no longer its child
    Dead { pid: u32 },
}

/// What the environment says of this run's supervisor, read once.
pub(crate) fn seen() -> &'static Supervisor {
    static SEEN: OnceLock<Supervisor> = OnceLock::new();
    SEEN.get_or_init(|| from_env(environment))
}

/// The process environment's variable `name`.
#[cfg(not(test))]
fn environment(name: &str) -> Option<String> {
    std::env::var(name).ok()
}

/// Unit tests see no supervisor whatever started them: `cargo test` run
/// by a supervised app (its merge queue, an agent's shell) inherits the
/// app's `AURA_SUPERVISED`, which would add the supervisor's row to every
/// channel's MEMBERS. Tests of the variables go through [`from_env`].
#[cfg(test)]
fn environment(_name: &str) -> Option<String> {
    None
}

/// The supervisor `var` (the environment, by name) describes.
pub(crate) fn from_env(var: impl Fn(&str) -> Option<String>) -> Supervisor {
    Supervisor {
        on: var(SUPERVISED).is_some(),
        restarts: var(RESTARTS).and_then(|n| n.parse().ok()).unwrap_or(0),
        last: var(LAST_END).zip(var(RESTARTED_AT).and_then(|at| at.parse().ok())),
        started_ms: var(STARTED_AT).and_then(|at| at.parse().ok()),
        run: supervision::from_env(var),
    }
}

/// How the supervisor with `pid` stands, given this process's `parent`
/// and how long ago its status last changed (`None` without one). A
/// supervisor that names no pid (an older build) can't be checked.
pub(crate) fn liveness(
    pid: Option<u32>,
    parent: Option<u32>,
    status_silent: Option<Duration>,
) -> Liveness {
    let Some(pid) = pid else {
        return Liveness::Watching;
    };
    if parent.is_some_and(|parent| parent != pid) {
        return Liveness::Dead { pid };
    }
    match status_silent {
        Some(silent) if silent < STALE_AFTER => Liveness::Watching,
        silent => Liveness::Stale {
            silent_s: silent.map(|silent| silent.as_secs()),
        },
    }
}

/// This process's parent, where it can be read.
pub(crate) fn parent_pid() -> Option<u32> {
    #[cfg(unix)]
    {
        rustix::process::getppid().and_then(|pid| u32::try_from(pid.as_raw_nonzero().get()).ok())
    }
    #[cfg(not(unix))]
    {
        None
    }
}

/// The supervisor's status in its run folder `dir`.
pub(crate) fn read_status(dir: &Path) -> Option<SupervisorStatus> {
    supervision::read_json(&supervision::status_path(dir))
}

/// What the supervisor does now, as its row and instance say it.
pub(crate) fn title(seen: &Supervisor, liveness: Liveness) -> String {
    match liveness {
        Liveness::Watching => watching_title(seen),
        Liveness::Stale { silent_s: None } => "Stale: the supervisor says nothing".to_string(),
        Liveness::Stale {
            silent_s: Some(silent),
        } => match silent / 60 {
            0 => "Stale: last checked on the app under a minute ago".to_string(),
            minutes => format!("Stale: last checked on the app {minutes} min ago"),
        },
        Liveness::Dead { pid } => {
            format!("Dead: the supervisor (pid {pid}) ended; this app is not watched")
        }
    }
}

/// What is wrong with the supervisor, while something is.
pub(crate) fn error(liveness: Liveness) -> Option<String> {
    match liveness {
        Liveness::Watching => None,
        Liveness::Stale { .. } => Some(
            "The supervisor stopped checking on the app: a crash or a freeze may not be \
             restarted"
                .to_string(),
        ),
        Liveness::Dead { .. } => {
            Some("Quit and start the app to have it watched again".to_string())
        }
    }
}

fn watching_title(seen: &Supervisor) -> String {
    let Some((how, at_ms)) = &seen.last else {
        return "Watching the app".to_string();
    };
    let at = i64::try_from(*at_ms)
        .ok()
        .and_then(chrono::DateTime::from_timestamp_millis)
        .map(|at| at.with_timezone(&chrono::Local).format("%H:%M").to_string())
        .unwrap_or_default();
    let times = match seen.restarts {
        1 => "once".to_string(),
        n => format!("{n} times"),
    };
    format!("Watching; started the app again {times}, last at {at} after it {how}")
}

/// The supervisor's last [`RECENT`] records across its journal's files,
/// `paths` newest first (`supervisor.jsonl`, `.1`, `.2`), oldest first;
/// a file that can't be read adds none.
pub(crate) fn recent_across(paths: &[PathBuf]) -> Vec<InstanceEvent> {
    let mut events: Vec<InstanceEvent> = Vec::new();
    for path in paths {
        if events.len() >= RECENT {
            break;
        }
        let mut older = recent_in(&read_tail(path));
        older.append(&mut events);
        events = older;
    }
    let extra = events.len().saturating_sub(RECENT);
    events.drain(..extra);
    events
}

/// The last [`TAIL_BYTES`] of the file at `path`; empty when it can't be
/// read.
fn read_tail(path: &Path) -> String {
    let Ok(mut file) = std::fs::File::open(path) else {
        return String::new();
    };
    let length = file.metadata().map_or(0, |meta| meta.len());
    let from = length.saturating_sub(TAIL_BYTES);
    if file.seek(SeekFrom::Start(from)).is_err() {
        return String::new();
    }
    let mut tail = Vec::new();
    if file.take(TAIL_BYTES).read_to_end(&mut tail).is_err() {
        return String::new();
    }
    String::from_utf8_lossy(&tail).into_owned()
}

/// The supervisor's records among the journal lines of `text`, the
/// newest [`RECENT`], oldest first. A line cut at the start of a read
/// tail, or not JSON, is skipped.
pub(crate) fn recent_in(text: &str) -> Vec<InstanceEvent> {
    let mut events: Vec<InstanceEvent> = text.lines().filter_map(event_of).collect();
    let extra = events.len().saturating_sub(RECENT);
    events.drain(..extra);
    events
}

/// The event one journal line is, when it is one of the supervisor's.
fn event_of(line: &str) -> Option<InstanceEvent> {
    let record: serde_json::Value = serde_json::from_str(line).ok()?;
    let text = text_of(&record)?;
    let at = record.get("at").and_then(serde_json::Value::as_str)?;
    let at = chrono::DateTime::parse_from_rfc3339(at).ok()?;
    Some(InstanceEvent {
        at_ms: u64::try_from(at.timestamp_millis()).unwrap_or(0),
        text,
    })
}

/// What one of the supervisor's records says, a short line.
fn text_of(record: &serde_json::Value) -> Option<String> {
    let field = |name: &str| record.get(name).and_then(serde_json::Value::as_str);
    let number = |name: &str| record.get(name).and_then(serde_json::Value::as_u64);
    let text = match field("event")? {
        "app_restart" => {
            let how = field("how").unwrap_or("ended");
            match number("pause_s") {
                Some(pause) => format!("Started the app again after it {how}, {pause} s later"),
                None => format!("Started the app again after it {how}"),
            }
        }
        "app_gave_up" => format!(
            "Gave up starting the app: {}",
            field("why").unwrap_or("it ended")
        ),
        "app_unresponsive" => "Ended the app: it was frozen".to_string(),
        "app_quit_overdue"
            if record.get("restart").and_then(serde_json::Value::as_bool) == Some(true) =>
        {
            "Ended the app: its restart hung".to_string()
        }
        "app_quit_overdue" => "Ended the app: its quit hung".to_string(),
        "app_exit_hung" => "Ended the app: its exit after a freeze hung".to_string(),
        "app_unkillable" => format!(
            "The app could not be ended (state {}): the kernel holds it",
            field("state").unwrap_or("?")
        ),
        "app_taken_over" => format!(
            "Ended an app a gone supervisor left: {}",
            field("why").unwrap_or("it hung")
        ),
        "relaunch_waited" => format!(
            "Waited {} s for the app before to end",
            number("waited_s").unwrap_or(0)
        ),
        "supervisor_start" => "Started watching the app".to_string(),
        "supervisor_end" => format!("Stopped watching: {}", field("why").unwrap_or("it ended")),
        _ => return None,
    };
    Some(text)
}
