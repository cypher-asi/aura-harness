//! The runner's heartbeat while a run is under way
//! (`docs/merge-queue-runner.md`, "Heartbeat and run state").
//!
//! Every [`PULSE_EVERY`] the feed sends a [`Pulse`] for each entry of the
//! run under way ([`beat`]). While a check runs, the pulse also says how its
//! processes are doing ([`CheckPulse`]): whether any of them still runs,
//! how much CPU time they have used, which command runs now, the crates
//! compiled and tests finished so far, and the tests running now and for
//! how long. A listener can then tell a run that works without printing
//! from one whose processes sit idle (likely hung) and from one whose
//! runner stopped beating (gone).
//!
//! ## Invariants
//!
//! - A pulse is not kept as history: the feed keeps each entry's latest
//!   one, as it keeps its status ([`super::LiveEvent::is_kept`]).
//! - The heartbeat runs from [`super::Feed::begin`] to
//!   [`super::Feed::end`] and stops once no run is under way, so a run that
//!   never ended does not beat for ever.
//! - Processes are read from `/proc`, on Linux only. Elsewhere a check's
//!   pulse leaves `alive` unknown and counts only what its log says.

use serde::{Deserialize, Serialize};
use std::sync::{Arc, Mutex, PoisonError};
use std::time::{Duration, Instant};

mod beat;
mod procs;
mod sample;

pub(super) use beat::beat;

/// How often a run under way sends its heartbeat.
pub const PULSE_EVERY: Duration = Duration::from_secs(15);
/// Most running tests a pulse names, the longest running first.
pub const RUNNING_TESTS: usize = 10;

/// The runner's heartbeat for a run under way.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Pulse {
    /// Seconds until the next one, so a listener can tell one is late
    pub every_secs: u32,
    /// The check running now, when one is
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub check: Option<CheckPulse>,
    /// What the run waits on outside it, when it does: a GitHub check, a
    /// read of the remote, the landing push ([`super::WaitingOn`])
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub waiting: Option<super::WaitingOn>,
}

/// How a running check's processes are doing.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct CheckPulse {
    /// The check's command, as its config sets it
    pub command: String,
    /// What runs in it now: its first cargo command, else its newest
    /// process, with its arguments
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub running: Option<String>,
    /// Whether any of its processes still runs; `None` where processes
    /// can't be read
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub alive: Option<bool>,
    /// Its processes that still run
    #[serde(default)]
    pub processes: u32,
    /// CPU seconds its processes have used, those they waited for included
    #[serde(default)]
    pub cpu_secs: u64,
    /// Seconds since it last moved: used CPU, compiled a crate or
    /// finished a test
    #[serde(default)]
    pub idle_secs: u64,
    /// Crates compiled so far
    #[serde(default)]
    pub compiled: u32,
    /// Tests finished so far, passed or not, in every test run of the check
    #[serde(default)]
    pub tests_finished: u32,
    /// Tests running now, the longest running first, at most
    /// [`RUNNING_TESTS`]
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub tests_running: Vec<RunningTest>,
}

/// A test running now.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct RunningTest {
    /// Its binary and name (`aura_app tests::slow_one`), or a test
    /// binary running all its tests (`aura_app`)
    pub name: String,
    /// Seconds it has been running
    pub secs: u64,
}

/// What a check's log said so far that the heartbeat reports.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub(crate) struct LogCounts {
    /// `Compiling` lines
    pub compiled: u32,
    /// Tests finished, passed or not
    pub finished: u32,
    /// Tests libtest said run for over 60 s and that haven't finished,
    /// with when it said so
    pub slow: Vec<(String, Instant)>,
}

/// A check the heartbeat reports on, shared by the code that runs it,
/// which names its process group, and the follower of its log, which
/// counts what it said. Clones share it.
#[derive(Debug, Clone)]
pub(crate) struct CheckWatch {
    inner: Arc<Mutex<Watched>>,
}

#[derive(Debug, Clone, Default)]
pub(crate) struct Watched {
    /// The check's command
    pub command: String,
    /// Its process group, once it started
    pub group: Option<u32>,
    /// What its log said so far
    pub counts: LogCounts,
}

impl CheckWatch {
    /// A watch on the check running `command`.
    #[must_use]
    pub(crate) fn new(command: &str) -> Self {
        Self {
            inner: Arc::new(Mutex::new(Watched {
                command: command.to_string(),
                ..Watched::default()
            })),
        }
    }

    /// Its check started, leading process group `group`.
    pub(crate) fn started(&self, group: u32) {
        self.lock().group = Some(group);
    }

    /// Its log said `counts` so far.
    pub(crate) fn counted(&self, counts: &LogCounts) {
        let mut watched = self.lock();
        if watched.counts != *counts {
            watched.counts.clone_from(counts);
        }
    }

    /// What is known of its check now.
    #[must_use]
    pub(crate) fn watched(&self) -> Watched {
        self.lock().clone()
    }

    fn lock(&self) -> std::sync::MutexGuard<'_, Watched> {
        self.inner.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

impl super::Feed {
    /// Start the heartbeat of the run beginning in `state`, stopping the
    /// last one's. Outside a Tokio runtime there is nothing to beat on.
    pub(super) fn start_beat(&self, state: &mut super::FeedState) {
        if let Some(old) = state.beat.take() {
            old.cancel();
        }
        let Ok(runtime) = tokio::runtime::Handle::try_current() else {
            return;
        };
        let stop = tokio_util::sync::CancellationToken::new();
        runtime.spawn(beat(self.clone(), stop.clone()));
        state.beat = Some(stop);
    }

    /// The run under way here runs the check `watch` follows now (`None`:
    /// no check runs).
    pub(crate) fn watch(&self, watch: Option<CheckWatch>) {
        self.state().watched = watch;
    }

    /// The check the run under way here runs now.
    pub(super) fn watched(&self) -> Option<CheckWatch> {
        self.state().watched.clone()
    }

    /// Send `pulse` for each entry of the run under way; `false` when no
    /// run is.
    pub(super) fn pulse(&self, pulse: &Pulse) -> bool {
        if self.state().running.is_empty() {
            return false;
        }
        self.each(|| super::LiveKind::Pulse(pulse.clone()));
        true
    }
}

#[cfg(test)]
mod tests;
