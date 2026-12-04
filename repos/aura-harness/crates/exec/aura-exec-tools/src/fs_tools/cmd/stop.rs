//! Foreground commands the user can stop while they run.
//!
//! A command a tool call runs in the foreground is registered here, under
//! the agent that made the call, until it exits. [`stop_commands`] asks
//! its process group to end; the call then returns what the command
//! printed so far with [`STOPPED_NOTE`], and the agent's turn goes on.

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

struct Running {
    agent_id: String,
    /// Leader of the command's process group.
    pid: u32,
    /// When the command's own timeout is up. A command still here after
    /// this is wedged: its wait did not return.
    deadline: Instant,
    stopped_at: Option<Instant>,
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
        let key = next_key();
        running().insert(
            key,
            Running {
                agent_id: agent_id.clone(),
                pid,
                deadline: Instant::now() + timeout,
                stopped_at: None,
            },
        );
        Self(Some(key))
    }

    /// When the user stopped the command, if they did.
    pub(super) fn stopped_at(&self) -> Option<Instant> {
        let key = self.0?;
        running().get(&key)?.stopped_at
    }

    /// Whether the stopped command has had its grace and must be killed.
    pub(super) fn overdue(&self) -> bool {
        self.stopped_at()
            .is_some_and(|at| at.elapsed() > STOP_GRACE)
    }

    /// `result`, with the note that the user stopped the command when
    /// they did. A command that succeeded finished before the stop
    /// reached it.
    pub(super) fn annotate(&self, mut result: ToolResult) -> ToolResult {
        if result.ok || self.stopped_at().is_none() {
            return result;
        }
        let mut stderr = result.stderr.to_vec();
        if !stderr.is_empty() && !stderr.ends_with(b"\n") {
            stderr.push(b'\n');
        }
        stderr.extend_from_slice(STOPPED_NOTE.as_bytes());
        result.stderr = stderr.into();
        result.with_metadata("stopped_by_user", "true")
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

/// Whether a stop has been asked for a foreground command of `agent_id`.
#[doc(hidden)]
pub fn command_was_stopped(agent_id: &str) -> bool {
    running()
        .values()
        .any(|command| command.agent_id == agent_id && command.stopped_at.is_some())
}

/// A foreground command registered already past its deadline, so a sweep
/// can see it. Dropping it is the command ending.
#[doc(hidden)]
pub struct PastDeadline(u64);

impl Drop for PastDeadline {
    fn drop(&mut self) {
        running().remove(&self.0);
    }
}

/// Register a foreground command of `agent_id` that is already past its
/// deadline. For tests of the stall sweep.
#[doc(hidden)]
pub fn register_past_deadline(agent_id: &str) -> PastDeadline {
    let key = next_key();
    running().insert(
        key,
        Running {
            agent_id: agent_id.to_string(),
            // Not a process. `stop_commands` signals it and ignores the miss.
            pid: u32::MAX,
            deadline: Instant::now()
                .checked_sub(Duration::from_secs(1))
                .unwrap_or_else(Instant::now),
            stopped_at: None,
        },
    );
    PastDeadline(key)
}

/// Stop the foreground commands of the agent with hex id `agent_id`:
/// `SIGTERM` to each one's process group, or `SIGKILL` to one already
/// stopped. Returns how many there were.
pub fn stop_commands(agent_id: &str) -> usize {
    stop_where(|command| command.agent_id == agent_id, false)
}

/// Kill the foreground commands of the agent with hex id `agent_id`, as
/// the app quits: `SIGKILL` to each one's process group, as background
/// commands get, with no grace. Their tool calls then return at once, so
/// neither a turn nor the runtime's blocking threads wait on them, and
/// none outlives the app. Returns how many there were.
pub fn kill_commands(agent_id: &str) -> usize {
    stop_where(|command| command.agent_id == agent_id, true)
}

/// Signal the process group of each foreground command `pick` picks:
/// `SIGKILL` when `force`, else `SIGTERM` the first time and `SIGKILL`
/// after. Returns how many it picked.
fn stop_where(pick: impl Fn(&Running) -> bool, force: bool) -> usize {
    let targets: Vec<(u32, bool)> = running()
        .values_mut()
        .filter(|command| pick(command))
        .map(|command| {
            let again = command.stopped_at.is_some();
            command.stopped_at.get_or_insert_with(Instant::now);
            (command.pid, force || again)
        })
        .collect();
    for (pid, force) in &targets {
        signal_group(*pid, *force);
    }
    targets.len()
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

#[cfg(all(test, unix))]
mod tests {
    use super::*;
    use crate::sandbox::Sandbox;
    use aura_core_types::AgentId;
    use std::thread;

    fn tags() -> ProcessTags {
        ProcessTags {
            agent_id: Some(AgentId::generate().to_hex()),
            tool_use_id: Some("toolu_stop".into()),
            ..ProcessTags::default()
        }
    }

    fn registered(agent: &str) -> bool {
        running().values().any(|command| command.agent_id == agent)
    }

    /// Stop `agent`'s command once it has run for a moment.
    fn stop_soon(agent: String) -> thread::JoinHandle<()> {
        thread::spawn(move || {
            let deadline = Instant::now() + Duration::from_secs(5);
            while !registered(&agent) {
                assert!(Instant::now() < deadline, "command never registered");
                thread::sleep(Duration::from_millis(10));
            }
            thread::sleep(Duration::from_millis(300));
            assert_eq!(stop_commands(&agent), 1);
        })
    }

    fn stopped_note(result: &ToolResult) -> bool {
        result.metadata.get("stopped_by_user").map(String::as_str) == Some("true")
            && String::from_utf8_lossy(&result.stderr).contains("[STOPPED]")
    }

    #[test]
    fn stopping_returns_the_output_so_far() {
        let dir = tempfile::tempdir().unwrap();
        let sandbox = Sandbox::new(dir.path()).unwrap();
        let tags = tags();
        let agent = tags.agent_id.clone().unwrap();
        let stopper = stop_soon(agent.clone());
        let start = Instant::now();

        let result = super::super::wait::cmd_run_shell_script(
            &sandbox,
            "echo started; sleep 30",
            None,
            60_000,
            &tags,
        )
        .unwrap();

        stopper.join().unwrap();
        assert!(start.elapsed() < Duration::from_secs(10));
        assert!(!result.ok);
        assert!(stopped_note(&result), "{result:?}");
        assert!(String::from_utf8_lossy(&result.stderr).contains("started"));
        assert!(!registered(&agent));
    }

    #[test]
    fn a_command_ignoring_term_is_killed_after_the_grace() {
        let dir = tempfile::tempdir().unwrap();
        let sandbox = Sandbox::new(dir.path()).unwrap();
        let tags = tags();
        let stopper = stop_soon(tags.agent_id.clone().unwrap());
        let start = Instant::now();

        let result = super::super::wait::cmd_run_shell_script(
            &sandbox,
            "trap '' TERM; echo started; sleep 30",
            None,
            60_000,
            &tags,
        )
        .unwrap();

        stopper.join().unwrap();
        assert!(start.elapsed() >= STOP_GRACE);
        assert!(start.elapsed() < Duration::from_secs(10));
        assert!(stopped_note(&result), "{result:?}");
    }

    #[test]
    fn a_quit_kills_a_command_ignoring_term_without_waiting_the_grace() {
        let dir = tempfile::tempdir().unwrap();
        let sandbox = Sandbox::new(dir.path()).unwrap();
        let tags = tags();
        let agent = tags.agent_id.clone().unwrap();
        let killer = thread::spawn(move || {
            let deadline = Instant::now() + Duration::from_secs(5);
            while !registered(&agent) {
                assert!(Instant::now() < deadline, "command never registered");
                thread::sleep(Duration::from_millis(10));
            }
            thread::sleep(Duration::from_millis(300));
            assert_eq!(kill_commands(&agent), 1);
        });
        let start = Instant::now();

        let result = super::super::wait::cmd_run_shell_script(
            &sandbox,
            "trap '' TERM; echo started; sleep 30",
            None,
            60_000,
            &tags,
        )
        .unwrap();

        killer.join().unwrap();
        assert!(start.elapsed() < STOP_GRACE, "{:?}", start.elapsed());
        assert!(!result.ok);
    }

    #[test]
    fn stopping_a_terminal_command_keeps_its_output() {
        let dir = tempfile::tempdir().unwrap();
        let sandbox = Sandbox::new(dir.path()).unwrap();
        let tags = tags();
        let stopper = stop_soon(tags.agent_id.clone().unwrap());

        let result = super::super::pty::cmd_run_in_pty(
            &sandbox,
            &super::super::pty::PtyCommand::ShellScript("echo started; sleep 30"),
            None,
            80,
            60_000,
            &tags,
        )
        .expect("pseudo-terminal available")
        .unwrap();

        stopper.join().unwrap();
        assert!(!result.ok);
        assert!(stopped_note(&result), "{result:?}");
        assert!(String::from_utf8_lossy(&result.stdout).contains("started"));
    }

    #[test]
    fn commands_without_an_agent_are_not_registered() {
        assert!(
            Registration::new(&ProcessTags::default(), Some(1), Duration::from_secs(1))
                .0
                .is_none()
        );
    }
}

#[cfg(test)]
mod deadline_tests {
    use super::*;

    #[test]
    fn a_command_past_its_deadline_is_listed_until_it_ends() {
        let agent = "agent-past-deadline-listed";
        let listed = |agent: &str| {
            commands_past_deadline()
                .into_iter()
                .any(|command| command.agent_id == agent)
        };
        assert!(!listed(agent));
        let held = register_past_deadline(agent);
        assert!(listed(agent));
        assert_eq!(stop_commands(agent), 1);
        assert!(command_was_stopped(agent));
        drop(held);
        assert!(!listed(agent));
        assert!(!command_was_stopped(agent));
    }
}
