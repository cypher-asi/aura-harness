//! What a running merge is doing when it is quiet, from the runner's
//! heartbeat (`docs/merge-queue-runner.md`, "Heartbeat and run state"):
//! talking, quiet with nothing to say why, working without a word, idle
//! (its check's processes alive but using no CPU and finishing nothing,
//! likely hung) or dead (its check's processes gone, or no heartbeat).
//! A step that runs no check but waits on something outside it (the land
//! step on a GitHub check, a read of the remote, the landing push) says
//! what and for how long: waiting, not quiet.
//!
//! Without any heartbeat (a runner from before it beat, a step that runs
//! no check, or a feed that doesn't reach the hub) a run reads quiet
//! after [`QUIET_AFTER`] and stuck after [`STUCK_AFTER`] of silence, but
//! not while its step is within half again its usual time
//! (`MergeLiveView::on_time_at`). With one, stuck follows the state:
//! never while working, after [`IDLE_STUCK_AFTER`] idle, at once when
//! dead.

use serde::{Deserialize, Serialize};

/// Seconds a running merge may say nothing before it reads as quiet.
pub const QUIET_AFTER: i64 = 3 * 60;
/// Seconds of silence after which a running merge with no heartbeat to
/// tell why reads as stuck: the landing lease's time to live, past which
/// the runner's heal steps in.
pub const STUCK_AFTER: i64 = 10 * 60;
/// Seconds a check's processes may go without moving (no CPU, no crate
/// compiled, no test finished) before the run reads as idle.
pub const IDLE_AFTER: i64 = 3 * 60;
/// Seconds idle after which an idle run reads as stuck.
pub const IDLE_STUCK_AFTER: i64 = 5 * 60;
/// Least seconds a heartbeat may be late by before the runner reads as
/// gone; past three of its beats otherwise.
const LATE_LEAST: i64 = 60;

/// The runner's latest heartbeat for a running merge.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct PulseView {
    /// When the runner sent it, Unix seconds
    pub at: i64,
    /// Seconds until its next one
    pub every: i64,
    /// Its check's processes, while a check runs
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub check: Option<CheckView>,
    /// What the run waits on outside it, when it does
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub waiting: Option<WaitingView>,
}

/// What a run waits on outside it, as its heartbeat said.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct WaitingView {
    /// What it waits on (`GitHub check cargo test on PR #889`)
    pub what: String,
    /// Since when, Unix seconds
    pub since: i64,
}

impl PulseView {
    /// Seconds after it the next one is late enough to read as gone.
    #[must_use]
    pub fn late_after(&self) -> i64 {
        (self.every * 3).max(LATE_LEAST)
    }
}

/// How a running check's processes are doing, as its heartbeat said.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct CheckView {
    /// The check's command
    pub command: String,
    /// What runs in it now (`cargo nextest run -p aura-app`)
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub running: Option<String>,
    /// Whether any of its processes still runs; `None` when unknown
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub alive: Option<bool>,
    /// Its processes that still run
    #[serde(default)]
    pub processes: u32,
    /// CPU seconds they used
    #[serde(default)]
    pub cpu_secs: u64,
    /// Seconds since it last used CPU, compiled a crate or finished a test
    #[serde(default)]
    pub idle_secs: u64,
    /// Crates compiled so far
    #[serde(default)]
    pub compiled: u32,
    /// Tests finished so far
    #[serde(default)]
    pub tests_finished: u32,
    /// Tests running now, the longest running first
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub tests_running: Vec<RunningTestView>,
}

/// A test running now and for how long.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct RunningTestView {
    /// Its binary and name, or a binary running all its tests
    pub name: String,
    /// Seconds it has been running
    pub secs: u64,
}

/// Why a run reads as dead.
#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub enum Death {
    /// The runner's heartbeat stopped this many seconds ago
    NoHeartbeat {
        /// Seconds since the last one
        secs: i64,
    },
    /// The check's processes are all gone while its step still runs
    ProcessesGone,
}

/// What a running merge is doing.
#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub enum RunState {
    /// It said something lately
    Talking,
    /// It went quiet, and no heartbeat says why
    Quiet,
    /// It went quiet, and its check's processes are at work
    Working,
    /// Its check's processes are alive but haven't moved for `secs`:
    /// likely hung
    Idle {
        /// Seconds since they last moved
        secs: i64,
    },
    /// Its runner or its check's processes are gone
    Dead(Death),
    /// It went quiet waiting on something outside it, for `secs`: a
    /// GitHub check, a read of the remote, the landing push
    Waiting {
        /// Seconds it has waited on it
        secs: i64,
    },
}

impl RunState {
    /// Its name, as `queue_status` says it.
    #[must_use]
    pub const fn name(self) -> &'static str {
        match self {
            Self::Talking => "talking",
            Self::Quiet => "quiet",
            Self::Working => "working",
            Self::Idle { .. } => "idle",
            Self::Dead(_) => "dead",
            Self::Waiting { .. } => "waiting",
        }
    }

    /// The state of a run quiet for `quiet` seconds at `now`, as `pulse`
    /// (its latest heartbeat, if any) tells.
    #[must_use]
    pub fn of(quiet: i64, pulse: Option<&PulseView>, now: i64) -> Self {
        let is_quiet = quiet >= QUIET_AFTER;
        let Some(pulse) = pulse else {
            return if is_quiet { Self::Quiet } else { Self::Talking };
        };
        let since = (now - pulse.at).max(0);
        if since > pulse.late_after() {
            return Self::Dead(Death::NoHeartbeat { secs: since });
        }
        let Some(check) = &pulse.check else {
            return match (&pulse.waiting, is_quiet) {
                (_, false) => Self::Talking,
                (Some(waiting), true) => Self::Waiting {
                    secs: (now - waiting.since).max(0),
                },
                (None, true) => Self::Quiet,
            };
        };
        if check.alive == Some(false) {
            return Self::Dead(Death::ProcessesGone);
        }
        let idle = i64::try_from(check.idle_secs).unwrap_or(i64::MAX);
        match (is_quiet, idle >= IDLE_AFTER) {
            (false, _) => Self::Talking,
            (true, true) => Self::Idle { secs: idle },
            (true, false) => Self::Working,
        }
    }
}

/// A running merge that went quiet, or whose runner or check is gone.
#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct Quiet {
    /// Seconds since it last said something
    pub secs: i64,
    /// It reads as stuck: dead, idle past [`IDLE_STUCK_AFTER`], or silent
    /// past [`STUCK_AFTER`] with no heartbeat to tell why
    pub stuck: bool,
    /// What it is doing
    pub state: RunState,
}

impl Quiet {
    /// `quiet` seconds silent in `state`, stuck as the state says.
    #[must_use]
    pub const fn new(secs: i64, state: RunState) -> Self {
        let stuck = match state {
            RunState::Talking | RunState::Working | RunState::Waiting { .. } => false,
            RunState::Quiet => secs >= STUCK_AFTER,
            RunState::Idle { secs: idle } => idle >= IDLE_STUCK_AFTER,
            RunState::Dead(_) => true,
        };
        Self { secs, stuck, state }
    }

    /// `quiet 4 min`, `quiet 17 min, working`, `idle 6 min, likely
    /// hung`, `no heartbeat for 3 min`, or `no word for 12 min` once
    /// stuck with nothing to say why.
    #[must_use]
    pub fn label(self) -> String {
        let minutes = self.secs / 60;
        match self.state {
            RunState::Working => format!("quiet {minutes} min, working"),
            RunState::Waiting { secs } => format!("quiet {minutes} min, waiting {} min", secs / 60),
            RunState::Idle { secs } if self.stuck => {
                format!("idle {} min, likely hung", secs / 60)
            }
            RunState::Idle { secs } => format!("quiet {minutes} min, idle {} min", secs / 60),
            RunState::Dead(Death::NoHeartbeat { secs }) => {
                format!("no heartbeat for {} min", secs / 60)
            }
            RunState::Dead(Death::ProcessesGone) => "its check's processes are gone".to_string(),
            RunState::Talking | RunState::Quiet if self.stuck => {
                format!("no word for {minutes} min")
            }
            RunState::Talking | RunState::Quiet => format!("quiet {minutes} min"),
        }
    }
}

impl Quiet {
    /// [`Self::label`], naming what a waiting run waits on as `pulse`
    /// says: `quiet 12 min, waiting 11 min on GitHub check cargo test on
    /// PR #889`.
    #[must_use]
    pub fn said(self, pulse: Option<&PulseView>) -> String {
        let waiting = pulse.and_then(|pulse| pulse.waiting.as_ref());
        match (self.state, waiting) {
            (RunState::Waiting { .. }, Some(waiting)) => {
                format!("{} on {}", self.label(), waiting.what)
            }
            _ => self.label(),
        }
    }
}

#[cfg(test)]
mod tests;
