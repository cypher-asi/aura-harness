//! Foreground commands that can be stopped while they run.
//!
//! A command a tool call runs in the foreground is registered here, under
//! the agent that made the call, until it exits. [`stop_commands`] (the
//! user's Stop) and [`interrupt_commands`] (a message the user sent into
//! the agent's running turn) ask its process group to end; the call then
//! returns what the command printed so far with a note saying why, and
//! the agent's turn goes on. An interrupted call returns at once, so the
//! turn's next step reads the message instead of waiting for, say, a
//! silent `sleep 590` to end.
//!
//! # Invariants
//!
//! * The first stop's cause is the one the result reports; a second stop
//!   of either kind escalates to `SIGKILL`.
//! * [`interrupt_commands`] picks only commands a tool call started
//!   (registered with a `tool_use_id`): the user's own terminal lines
//!   keep running.

use super::ProcessTags;
use aura_core_types::ToolResult;
use std::collections::HashMap;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Mutex, MutexGuard, OnceLock, PoisonError};
use std::time::{Duration, Instant};

/// How long a stopped command has to exit on `SIGTERM` before its wait
/// loop kills it.
pub(super) const STOP_GRACE: Duration = Duration::from_secs(2);

/// What the model is told about a command the user stopped.
const STOPPED_NOTE: &str = "[STOPPED] The user stopped this command before it finished. \
     The output above is what it printed until then.";

/// What the model is told about a command a new message cut short.
const INTERRUPTED_NOTE: &str = "[INTERRUPTED] A new message arrived while this command ran, \
     so it was stopped before it finished. Read the message and answer it first; run the \
     command again only if you still need it. The output above is what it printed until then.";

/// Why a command was stopped.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum StopCause {
    /// The user pressed Stop, or the stall sweep stopped it.
    User,
    /// A message the user sent reached the agent's running turn.
    NewMessage,
}

impl StopCause {
    /// The note the model gets, and the metadata key set on the result.
    const fn note(self) -> (&'static str, &'static str) {
        match self {
            Self::User => (STOPPED_NOTE, "stopped_by_user"),
            Self::NewMessage => (INTERRUPTED_NOTE, "interrupted_by_message"),
        }
    }
}

/// When a command was first stopped, and why.
#[derive(Debug, Clone, Copy)]
struct Stopped {
    at: Instant,
    cause: StopCause,
}

struct Running {
    agent_id: String,
    /// Leader of the command's process group; `None` for a stand-in
    /// registered by a test, which nothing signals.
    pid: Option<u32>,
    /// Whether an agent's tool call started it (not the user's terminal).
    tool_call: bool,
    /// When the command's own timeout is up. A command still here after
    /// this is wedged: its wait did not return.
    deadline: Instant,
    stopped: Option<Stopped>,
}

/// A foreground command still registered after its timeout.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct OverdueCommand {
    /// Hex id of the agent that ran it.
    pub agent_id: String,
    /// Identity of this run, stable until the command ends.
    pub key: u64,
}

fn next_key() -> u64 {
    static NEXT: AtomicU64 = AtomicU64::new(0);
    NEXT.fetch_add(1, Ordering::Relaxed)
}

fn running() -> MutexGuard<'static, HashMap<u64, Running>> {
    static RUNNING: OnceLock<Mutex<HashMap<u64, Running>>> = OnceLock::new();
    RUNNING
        .get_or_init(Mutex::default)
        .lock()
        .unwrap_or_else(PoisonError::into_inner)
}

/// Register `command` under a new key, which is returned.
fn insert(command: Running) -> u64 {
    let key = next_key();
    running().insert(key, command);
    key
}

/// A running command's entry, removed when dropped.
pub(super) struct Registration(Option<u64>);

impl Registration {
    /// Register the command whose process group `pid` leads, run by the
    /// call `tags` describes, due by `timeout` from now. A command with
    /// no agent can't be stopped.
    pub(super) fn new(tags: &ProcessTags, pid: Option<u32>, timeout: Duration) -> Self {
        let (Some(agent_id), Some(pid)) = (&tags.agent_id, pid) else {
            return Self(None);
        };
        Self(Some(insert(Running {
            agent_id: agent_id.clone(),
            pid: Some(pid),
            tool_call: tags.tool_use_id.is_some(),
            deadline: Instant::now() + timeout,
            stopped: None,
        })))
    }

    fn stopped(&self) -> Option<Stopped> {
        let key = self.0?;
        running().get(&key)?.stopped
    }

    /// When the command was stopped, if it was.
    pub(super) fn stopped_at(&self) -> Option<Instant> {
        self.stopped().map(|stopped| stopped.at)
    }

    /// Whether the stopped command has had its grace and must be killed.
    pub(super) fn overdue(&self) -> bool {
        self.stopped_at()
            .is_some_and(|at| at.elapsed() > STOP_GRACE)
    }

    /// `result`, with the note saying why the command was stopped when
    /// it was. A command that succeeded finished before the stop reached
    /// it.
    pub(super) fn annotate(&self, mut result: ToolResult) -> ToolResult {
        let Some(stopped) = self.stopped().filter(|_| !result.ok) else {
            return result;
        };
        let (note, key) = stopped.cause.note();
        let mut stderr = result.stderr.to_vec();
        if !stderr.is_empty() && !stderr.ends_with(b"\n") {
            stderr.push(b'\n');
        }
        stderr.extend_from_slice(note.as_bytes());
        result.stderr = stderr.into();
        result.with_metadata(key, "true")
    }
}

impl Drop for Registration {
    fn drop(&mut self) {
        if let Some(key) = self.0 {
            running().remove(&key);
        }
    }
}

/// Foreground commands still registered after the timeout they were
/// started with. The stall sweep stops one, and stops the turn if it is
/// still here next time: the wait that should have returned did not.
pub fn commands_past_deadline() -> Vec<OverdueCommand> {
    let now = Instant::now();
    running()
        .iter()
        .filter(|(_, command)| now > command.deadline)
        .map(|(key, command)| OverdueCommand {
            agent_id: command.agent_id.clone(),
            key: *key,
        })
        .collect()
}

/// Stop the foreground commands of the agent with hex id `agent_id`:
/// `SIGTERM` to each one's process group, or `SIGKILL` to one already
/// stopped. Returns how many there were.
pub fn stop_commands(agent_id: &str) -> usize {
    stop_where(
        |command| command.agent_id == agent_id,
        false,
        StopCause::User,
    )
}

/// Cut short the foreground commands the tool calls of the agent with hex
/// id `agent_id` run, because a message reached its running turn: as
/// [`stop_commands`], but each call's result says a new message
/// interrupted it, and the user's own terminal lines are left alone.
/// Signals with `kill`, so async callers run it on a blocking thread.
/// Returns how many it stopped.
pub fn interrupt_commands(agent_id: &str) -> usize {
    let pick = |command: &Running| command.tool_call && command.agent_id == agent_id;
    stop_where(pick, false, StopCause::NewMessage)
}

/// Kill the foreground commands of the agent with hex id `agent_id`, as
/// the app quits: `SIGKILL` to each one's process group, as background
/// commands get, with no grace. Their tool calls then return at once, so
/// neither a turn nor the runtime's blocking threads wait on them, and
/// none outlives the app. Returns how many there were.
pub fn kill_commands(agent_id: &str) -> usize {
    stop_where(
        |command| command.agent_id == agent_id,
        true,
        StopCause::User,
    )
}

/// Signal the process group of each foreground command `pick` picks:
/// `SIGKILL` when `force`, else `SIGTERM` the first time and `SIGKILL`
/// after. A command stopped the first time keeps `cause`. Returns how
/// many it picked.
fn stop_where(pick: impl Fn(&Running) -> bool, force: bool, cause: StopCause) -> usize {
    let mut picked = 0;
    let targets: Vec<(u32, bool)> = running()
        .values_mut()
        .filter(|command| pick(command))
        .filter_map(|command| {
            picked += 1;
            let again = command.stopped.is_some();
            command.stopped.get_or_insert(Stopped {
                at: Instant::now(),
                cause,
            });
            command.pid.map(|pid| (pid, force || again))
        })
        .collect();
    for (pid, force) in &targets {
        signal_group(*pid, *force);
    }
    picked
}

/// Whether the user stopped a foreground command of `agent_id`.
#[doc(hidden)]
pub fn command_was_stopped(agent_id: &str) -> bool {
    stopped_by(agent_id, StopCause::User)
}

/// Whether a message cut short a foreground command of `agent_id`.
#[doc(hidden)]
pub fn command_was_interrupted(agent_id: &str) -> bool {
    stopped_by(agent_id, StopCause::NewMessage)
}

fn stopped_by(agent_id: &str, cause: StopCause) -> bool {
    running().values().any(|command| {
        command.agent_id == agent_id && command.stopped.is_some_and(|s| s.cause == cause)
    })
}

/// Whether a foreground command of `agent_id` is registered.
#[doc(hidden)]
pub fn has_running_command(agent_id: &str) -> bool {
    running()
        .values()
        .any(|command| command.agent_id == agent_id)
}

/// A stand-in for a foreground command, registered for tests of other
/// crates. Nothing is signalled for it; dropping it is the command ending.
#[doc(hidden)]
pub struct RegisteredCommand(u64);

impl Drop for RegisteredCommand {
    fn drop(&mut self) {
        running().remove(&self.0);
    }
}

/// A foreground command registered already past its deadline, so a sweep
/// can see it. Dropping it is the command ending.
#[doc(hidden)]
pub type PastDeadline = RegisteredCommand;

/// Register a stand-in for a command a tool call of `agent_id` runs, due
/// in an hour.
#[doc(hidden)]
pub fn register_tool_command(agent_id: &str) -> RegisteredCommand {
    RegisteredCommand(insert(stand_in(
        agent_id,
        Instant::now() + Duration::from_secs(3600),
    )))
}

/// Register a foreground command of `agent_id` that is already past its
/// deadline. For tests of the stall sweep.
#[doc(hidden)]
pub fn register_past_deadline(agent_id: &str) -> PastDeadline {
    let deadline = Instant::now()
        .checked_sub(Duration::from_secs(1))
        .unwrap_or_else(Instant::now);
    RegisteredCommand(insert(stand_in(agent_id, deadline)))
}

fn stand_in(agent_id: &str, deadline: Instant) -> Running {
    Running {
        agent_id: agent_id.to_string(),
        pid: None,
        tool_call: true,
        deadline,
        stopped: None,
    }
}

#[cfg(unix)]
fn signal_group(pid: u32, force: bool) {
    let signal = if force { "-KILL" } else { "-TERM" };
    let _ = std::process::Command::new("kill")
        .args([signal, "--", &format!("-{pid}")])
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::null())
        .status();
}

#[cfg(not(unix))]
fn signal_group(pid: u32, _force: bool) {
    let _ = std::process::Command::new("taskkill")
        .args(["/PID", &pid.to_string(), "/T", "/F"])
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::null())
        .status();
}

#[cfg(test)]
mod tests;
