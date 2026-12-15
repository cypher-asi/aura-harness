//! What the desktop app and its supervisor (`aura-desktop`
//! `supervise/`) share, so the supervisor can tell a live app from a hung
//! one without waiting for it to exit (`docs/app-supervisor.md`).
//!
//! Each supervisor owns a run folder, `AURA_HOME/run/supervisor-<pid>/`,
//! named to its app in [`RUN_DIR`] and [`SUPERVISOR_PID`]. In it:
//!
//! - `app.json`, the app's [`AppBeat`], written by the app's watchdog on
//!   each of its ticks, and at once when the app starts or quits;
//! - `supervisor.json`, the supervisor's [`SupervisorStatus`], written on
//!   its checks, which the app's panel reads to tell a dead supervisor.
//!
//! # Invariants
//!
//! - Both files are written whole or not at all: a temp file, then a
//!   rename. A reader sees the last whole write or nothing.
//! - Nobody compares wall clocks across processes. A reader keeps, on its
//!   own monotonic clock, when it last saw a file's `seq` change
//!   ([`SeqClock`]), and adds what the writer said then (`stuck_ms`,
//!   `phase_ms`). A machine asleep stops both clocks alike, and a writer
//!   that died shows as a `seq` that stops changing.
//! - The supervisor's records go to the swarm journal and to its own
//!   small journal, `logs/supervisor.jsonl` ([`journal_paths`]), which
//!   keeps its last records however busy the swarm journal is.

mod procfs;

pub use procfs::{is_alive, proc_state, start_ticks, threads_of};

use serde::{de::DeserializeOwned, Deserialize, Serialize};
use serde_json::Value;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

/// The supervisor's run folder, in the environment of an app it started.
pub const RUN_DIR: &str = "AURA_SUPERVISOR_RUN_DIR";
/// The supervisor's pid, in the environment of an app it started.
pub const SUPERVISOR_PID: &str = "AURA_SUPERVISOR_PID";

/// Longest a supervised app may go without moving before it is ended and
/// started again.
pub const FREEZE_LIMIT: Duration = Duration::from_secs(5 * 60);
/// How much sooner than [`FREEZE_LIMIT`] the app's own watchdog ends a
/// frozen app, so its thread dump and exit usually come first and the
/// supervisor's kill is the backstop.
pub const WATCHDOG_LEAD: Duration = Duration::from_secs(30);
/// A quit still running this long makes the app kill itself, supervised
/// or not, so a hung quit never holds the database lock for long.
pub const QUIT_OVERDUE: Duration = Duration::from_secs(30);
/// The supervisor ends an app quitting or restarting for this long.
pub const QUIT_DEADLINE: Duration = Duration::from_secs(40);
/// The supervisor ends an app whose watchdog's own exit has hung this
/// long.
pub const FROZE_GRACE: Duration = Duration::from_secs(30);
/// An app still there this long after its SIGKILL is recorded as one the
/// kernel holds (`app_unkillable`).
pub const KILL_WAIT: Duration = Duration::from_secs(10);
/// How often the supervisor writes its status.
pub const STATUS_EVERY: Duration = Duration::from_secs(5);

/// The supervisor journal grows to this before it rotates.
const JOURNAL_BYTES: u64 = 256 * 1024;
/// Rotated supervisor journals kept: `supervisor.jsonl.1` and `.2`.
const JOURNAL_KEEP: usize = 2;

/// Where the app stands, as its beat says.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Phase {
    /// Started; its watchdog isn't running yet
    Starting,
    /// Its watchdog runs
    Running,
    /// The user quit it: it must not be started again
    Quitting,
    /// The user asked it to restart (power menu)
    Restarting,
    /// Its watchdog found it frozen and is ending it, to be started again
    Froze,
}

/// The app's beat, `app.json`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct AppBeat {
    /// The app's pid
    pub pid: u32,
    /// When it started, in clock ticks since boot (Linux), so a pid used
    /// again is not taken for it
    pub start_ticks: Option<u64>,
    /// Goes up with each write
    pub seq: u64,
    /// How long its watchdog sees it stuck, 0 when it moves
    pub stuck_ms: u64,
    /// Where it stands
    pub phase: Phase,
    /// How long it has been there
    pub phase_ms: u64,
}

/// The supervisor's status, `supervisor.json`.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct SupervisorStatus {
    /// The supervisor's pid
    pub pid: u32,
    /// When it started, in clock ticks since boot (Linux)
    pub start_ticks: Option<u64>,
    /// When it started, in Unix milliseconds
    pub started_ms: u64,
    /// Goes up with each write
    pub seq: u64,
    /// The app it runs now
    pub child_pid: Option<u32>,
    /// How many times it started the app again
    pub restarts: u32,
}

/// The folder holding every supervisor's run folder in `home`.
#[must_use]
pub fn runs_dir(home: &Path) -> PathBuf {
    home.join("run")
}

/// The run folder of the supervisor with `pid` in `home`.
#[must_use]
pub fn run_dir(home: &Path, pid: u32) -> PathBuf {
    runs_dir(home).join(format!("supervisor-{pid}"))
}

/// The app's beat in `run_dir`.
#[must_use]
pub fn beat_path(run_dir: &Path) -> PathBuf {
    run_dir.join("app.json")
}

/// The supervisor's status in `run_dir`.
#[must_use]
pub fn status_path(run_dir: &Path) -> PathBuf {
    run_dir.join("supervisor.json")
}

/// The run folder and supervisor pid `var` (the environment, by name)
/// names, when a supervisor that writes one started this app.
pub fn from_env(var: impl Fn(&str) -> Option<String>) -> Option<(PathBuf, u32)> {
    let dir = var(RUN_DIR).filter(|dir| !dir.is_empty())?;
    let pid = var(SUPERVISOR_PID)?.parse().ok()?;
    Some((PathBuf::from(dir), pid))
}

/// Write `value` to `path` whole: to a temp file beside it, then renamed
/// over it.
///
/// # Errors
///
/// When it can't be serialized, written or renamed.
pub fn write_json(path: &Path, value: &impl Serialize) -> std::io::Result<()> {
    let text = serde_json::to_vec(value).map_err(std::io::Error::other)?;
    let mut temp = path.as_os_str().to_owned();
    temp.push(format!(".{}.tmp", std::process::id()));
    let temp = PathBuf::from(temp);
    std::fs::write(&temp, text)?;
    std::fs::rename(&temp, path).inspect_err(|_| {
        let _ = std::fs::remove_file(&temp);
    })
}

/// What `path` holds, when it holds a whole `T`.
#[must_use]
pub fn read_json<T: DeserializeOwned>(path: &Path) -> Option<T> {
    serde_json::from_slice(&std::fs::read(path).ok()?).ok()
}

/// When a file's writer last moved, by the reader's own monotonic clock.
#[derive(Debug, Clone, Default)]
pub struct SeqClock {
    last: Option<((u32, u64), Instant)>,
}

impl SeqClock {
    /// `key` (the writer's pid and `seq`) seen at `now`: how long ago it
    /// last changed, by this clock; `None` without one. The first key
    /// seen counts as a change.
    pub fn see(&mut self, key: Option<(u32, u64)>, now: Instant) -> Option<Duration> {
        let key = key?;
        match self.last {
            Some((last, since)) if last == key => Some(now.saturating_duration_since(since)),
            _ => {
                self.last = Some((key, now));
                Some(Duration::ZERO)
            }
        }
    }
}

/// `ms` milliseconds.
#[must_use]
pub fn millis(ms: u64) -> Duration {
    Duration::from_millis(ms)
}

/// Milliseconds of `took`, for the files.
#[must_use]
pub fn ms(took: Duration) -> u64 {
    u64::try_from(took.as_millis()).unwrap_or(u64::MAX)
}

/// The supervisor journal in `home`, newest first: `supervisor.jsonl`,
/// then its rotated `.1` and `.2`.
#[must_use]
pub fn journal_paths(home: &Path) -> Vec<PathBuf> {
    let path = aura_config::app_log_path(home).with_file_name("supervisor.jsonl");
    let rotated = (1..=JOURNAL_KEEP).map(|n| {
        let mut name = path.clone().into_os_string();
        name.push(format!(".{n}"));
        PathBuf::from(name)
    });
    std::iter::once(path.clone()).chain(rotated).collect()
}

/// Append one of the supervisor's records to the swarm journal and to
/// the supervisor journal in `home`.
pub fn record(home: &Path, event: &str, fields: Value) {
    super::swarm::record_in(home, event, fields.clone());
    let Some(path) = journal_paths(home).into_iter().next() else {
        return;
    };
    if let Ok(journal) = super::journal::Journal::open_limited(path, JOURNAL_BYTES, JOURNAL_KEEP) {
        journal.append(&super::swarm::line(event, fields));
    }
}

/// Write `line` to the supervisor journal at `path` rotating at `limit`
/// bytes: [`record`] with a limit a test can reach.
#[doc(hidden)]
pub fn append_limited(path: &Path, limit: u64, line: &str) {
    if let Ok(journal) =
        super::journal::Journal::open_limited(path.to_path_buf(), limit, JOURNAL_KEEP)
    {
        journal.append(line);
    }
}

#[cfg(test)]
mod tests;
