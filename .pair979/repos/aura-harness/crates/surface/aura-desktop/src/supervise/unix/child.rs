//! Starting the app as the supervisor's child: what it runs, what its
//! environment tells it, and how it is cut loose from the terminal.

use super::relay;
use aura_app::app_log::supervision::{RUN_DIR, SUPERVISOR_PID};
use aura_app::app_log::watchdog::{LAST_END, RESTARTED_AT, RESTARTS, STARTED_AT, SUPERVISED};
use std::ffi::OsString;
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};

/// What the supervisor runs as its child.
#[derive(Debug, Clone)]
pub(crate) struct ChildSpec {
    /// The program: this binary, in the app
    pub(crate) program: PathBuf,
    /// Its arguments
    pub(crate) args: Vec<OsString>,
    /// More of its environment (tests)
    pub(crate) env: Vec<(OsString, OsString)>,
}

/// What a child is told of its supervisor, in its environment.
pub(crate) struct Told<'a> {
    /// When the supervisor started, in Unix milliseconds
    pub(crate) started_ms: u64,
    /// The supervisor's run folder, when it has one
    pub(crate) run_dir: Option<&'a Path>,
    /// How many times it was started again and how its last run ended
    pub(crate) again: Option<(u32, &'a str)>,
}

/// Now, in Unix milliseconds.
pub(crate) fn now_ms() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |since| {
            u64::try_from(since.as_millis()).unwrap_or(u64::MAX)
        })
}

/// The command that starts `spec` with what it is `told`: in the
/// supervisor's process group, so that it can take a session of its own
/// as it starts (`super::super::leave_terminal`: no terminal stops it, and
/// the terminal's SIGHUP and Ctrl+C reach only the supervisor, which
/// decides), reading nothing, its output piped to the supervisor to relay. It gets the secrets the supervisor holds out of
/// its environment (`aura_config::env_file::restart_env`): the child is
/// the app, and takes them back out of its own at start.
fn command(spec: &ChildSpec, told: &Told<'_>) -> Command {
    let mut command = Command::new(&spec.program);
    for (name, value) in aura_config::env_file::restart_env() {
        command.env(name, value.as_str());
    }
    command
        .args(&spec.args)
        .envs(spec.env.iter().map(|(key, value)| (key, value)))
        .env(SUPERVISED, "1")
        .env(STARTED_AT, told.started_ms.to_string())
        .env(SUPERVISOR_PID, std::process::id().to_string())
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    if let Some(dir) = told.run_dir {
        command.env(RUN_DIR, dir);
    }
    if let Some((restarts, how)) = told.again {
        command
            .env(RESTARTS, restarts.to_string())
            .env(LAST_END, how)
            .env(RESTARTED_AT, now_ms().to_string());
    }
    command
}

/// Start `spec` with what it is `told`, its stdout and stderr relayed to
/// the supervisor's own.
pub(crate) fn spawn(spec: &ChildSpec, told: &Told<'_>) -> std::io::Result<Child> {
    let mut child = command(spec, told).spawn()?;
    if let Some(out) = child.stdout.take() {
        relay::relay(out, std::io::stdout(), "aura-relay-out");
    }
    if let Some(err) = child.stderr.take() {
        relay::relay(err, std::io::stderr(), "aura-relay-err");
    }
    Ok(child)
}
