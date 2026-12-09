//! Run a command under a pseudo-terminal, so it lays out and colors its
//! output the way it would in an interactive terminal (`ls` columns,
//! `git` / `grep` colors).
//!
//! [`run_in_pty`] is the core both callers share: it opens the terminal,
//! starts a command already set up, waits for it while streaming its
//! output, and registers it so the user can stop it. Agents' commands go
//! through [`cmd_run_in_pty`], which adds their environment (push block,
//! build limits, vault) and turns the run into a tool result; the user's
//! own terminal (`super::user_terminal`) adds only the display settings
//! ([`display_env`]).

use super::live::LiveOutput;
use super::output::{truncate_output, STDOUT_TRUNCATE_LIMIT};
use super::stop::Registration;
use crate::error::ToolError;
use crate::sandbox::Sandbox;
use aura_core_types::ToolResult;
use portable_pty::{native_pty_system, Child, CommandBuilder, PtySize};
use std::io::{Read, Write};
use std::sync::mpsc;
use std::time::{Duration, Instant};
use tracing::debug;

/// What to run inside the terminal.
pub(super) enum PtyCommand<'a> {
    /// A program spawned directly with `args`.
    Program {
        /// Executable name or path.
        program: &'a str,
        /// Arguments passed verbatim.
        args: &'a [String],
    },
    /// A script run by `sh -c` (`cmd.exe /C` on Windows).
    ShellScript(&'a str),
}

/// Terminal height reported to the program.
const ROWS: u16 = 50;
/// How long to keep reading after the program exits, for output still
/// buffered in the terminal.
const DRAIN_GRACE: Duration = Duration::from_millis(200);
/// Bytes kept from a runaway program before the rest is dropped.
const MAX_CAPTURE_BYTES: usize = 1 << 20;
/// Programs that only color their output when asked, as distro shell
/// aliases do (`alias ls='ls --color=auto'`).
#[cfg(target_os = "linux")]
pub(super) const COLOR_AUTO_PROGRAMS: &[&str] =
    &["ls", "dir", "vdir", "grep", "egrep", "fgrep", "diff"];

/// A command that ran to its end in a terminal.
pub(super) struct Finished {
    /// How it exited
    pub(super) status: portable_pty::ExitStatus,
    /// What it printed, stdout and stderr merged, ANSI styling kept
    pub(super) captured: Vec<u8>,
    /// Its stop registration, which knows whether the user stopped it
    pub(super) stop: Registration,
}

impl Finished {
    /// Its output with line endings resolved and the length capped.
    pub(super) fn output(&self) -> String {
        let output = normalize_terminal_output(&String::from_utf8_lossy(&self.captured));
        truncate_output(&output, STDOUT_TRUNCATE_LIMIT)
    }

    /// Its exit code; `-1` when it has none.
    pub(super) fn exit_code(&self) -> i32 {
        i32::try_from(self.status.exit_code()).unwrap_or(-1)
    }
}

/// Run `command` in a `cols`-wide pseudo-terminal.
///
/// Returns `None` when no pseudo-terminal can be opened, so the caller
/// can fall back to running over pipes. Output is the merged stdout and
/// stderr with ANSI styling kept and carriage returns resolved.
pub(super) fn cmd_run_in_pty(
    sandbox: &Sandbox,
    command: &PtyCommand<'_>,
    cwd: Option<&str>,
    cols: u16,
    timeout_ms: u64,
    tags: &super::ProcessTags,
) -> Option<Result<ToolResult, ToolError>> {
    let working_dir = match cwd {
        Some(dir) => match sandbox.resolve_existing(dir) {
            Ok(dir) => dir,
            Err(e) => return Some(Err(e)),
        },
        None => sandbox.root().to_path_buf(),
    };
    let builder = terminal_command(command, &working_dir, cols, tags);
    let finished = run_in_pty(builder, command_label(command), cols, timeout_ms, tags)?;
    Some(finished.map(|finished| terminal_result(&finished)))
}

/// Run `builder`, set up already (program, folder, environment), in a
/// `cols`-wide pseudo-terminal until it exits or `timeout_ms` passes.
/// Its output streams to `tags.output`, and it can be stopped as a
/// command of `tags.agent_id`. `label` names it in errors.
///
/// `None` when no pseudo-terminal can be opened.
pub(super) fn run_in_pty(
    builder: CommandBuilder,
    label: &str,
    cols: u16,
    timeout_ms: u64,
    tags: &super::ProcessTags,
) -> Option<Result<Finished, ToolError>> {
    let pair = open_pty(cols)?;

    let mut child = match spawn_in_terminal(pair.slave, builder, label) {
        Ok(child) => child,
        Err(e) => return Some(Err(e)),
    };

    // End-of-file on stdin, so programs that read it (`cat`, `wc`) finish
    // instead of waiting for input that never comes. The writer stays
    // open until output is read: dropping it types a newline, which the
    // terminal would echo.
    let writer = pair.master.take_writer().ok().map(|mut writer| {
        let _ = writer.write_all(b"\x04");
        writer
    });

    let reader = match pair.master.try_clone_reader() {
        Ok(reader) => reader,
        Err(e) => {
            let _ = kill_tree(child.as_mut());
            return Some(Err(ToolError::CommandFailed(format!(
                "Failed to read terminal output: {e}"
            ))));
        }
    };
    let (tx, rx) = mpsc::channel();
    std::thread::spawn(move || read_until_closed(reader, &tx));

    let stop = Registration::new(tags, child.process_id(), Duration::from_millis(timeout_ms));
    let mut captured = Vec::new();
    let live = &tags.output;
    let waited = wait_capturing(child.as_mut(), &rx, &mut captured, timeout_ms, &stop, live);
    let status = match waited {
        Ok(status) => status,
        Err(e) => {
            live.finish();
            return Some(Err(e));
        }
    };
    drain_after_exit(&rx, &mut captured, live);
    live.finish();
    drop(writer);
    drop(pair.master);

    Some(Ok(Finished {
        status,
        captured,
        stop,
    }))
}

/// A pseudo-terminal `cols` wide, or `None` when the system has none.
fn open_pty(cols: u16) -> Option<portable_pty::PtyPair> {
    match native_pty_system().openpty(PtySize {
        rows: ROWS,
        cols: cols.max(1),
        pixel_width: 0,
        pixel_height: 0,
    }) {
        Ok(pair) => Some(pair),
        Err(e) => {
            debug!(error = %e, "No pseudo-terminal; running over pipes");
            None
        }
    }
}

/// Start `builder` on the terminal's `slave` side, then let the slave go
/// so the terminal closes once the program and its children exit.
fn spawn_in_terminal(
    slave: Box<dyn portable_pty::SlavePty + Send>,
    builder: CommandBuilder,
    label: &str,
) -> Result<Box<dyn Child + Send + Sync>, ToolError> {
    let child = slave.spawn_command(builder);
    drop(slave);
    child.map_err(|e| ToolError::CommandFailed(format!("Failed to spawn command '{label}': {e}")))
}

/// `command` set up to run in `working_dir` in a `cols`-wide terminal,
/// with an agent's environment and `tags` in it.
fn terminal_command(
    command: &PtyCommand<'_>,
    working_dir: &std::path::Path,
    cols: u16,
    tags: &super::ProcessTags,
) -> CommandBuilder {
    let mut builder = command_builder(command);
    builder.cwd(working_dir);
    display_env(&mut builder, cols);
    agent_env(&mut builder);
    for (key, value) in tags.vars() {
        builder.env(key, value);
    }
    builder
}

/// Keep reading for [`DRAIN_GRACE`] after the program exits, for output
/// still buffered in the terminal.
fn drain_after_exit(rx: &mpsc::Receiver<Vec<u8>>, captured: &mut Vec<u8>, live: &LiveOutput) {
    let deadline = Instant::now() + DRAIN_GRACE;
    while let Ok(chunk) = rx.recv_timeout(deadline.saturating_duration_since(Instant::now())) {
        live.push(&chunk);
        capture(captured, &chunk);
    }
}

/// The tool result for a command that finished.
fn terminal_result(finished: &Finished) -> ToolResult {
    let output = finished.output();
    let exit_code = finished.exit_code();
    let result = if finished.status.success() {
        ToolResult::success("run_command", output)
    } else {
        let mut result = ToolResult::failure("run_command", String::new());
        result.stdout = output.into();
        result.exit_code = Some(exit_code);
        finished.stop.annotate(result)
    };
    result.with_metadata("exit_code", exit_code.to_string())
}

fn command_builder(command: &PtyCommand<'_>) -> CommandBuilder {
    match command {
        PtyCommand::Program { program, args } => {
            let mut builder = CommandBuilder::new(program);
            if wants_color_flag(program, args) {
                builder.arg("--color=auto");
            }
            builder.args(args.iter());
            builder
        }
        PtyCommand::ShellScript(script) => {
            #[cfg(windows)]
            let mut builder = CommandBuilder::new("cmd.exe");
            #[cfg(windows)]
            builder.args(["/C", script]);
            #[cfg(not(windows))]
            let mut builder = CommandBuilder::new("sh");
            #[cfg(not(windows))]
            builder.args(["-c", script]);
            builder
        }
    }
}

fn command_label<'a>(command: &PtyCommand<'a>) -> &'a str {
    match command {
        PtyCommand::Program { program, .. } => program,
        PtyCommand::ShellScript(script) => script,
    }
}

#[cfg(target_os = "linux")]
fn wants_color_flag(program: &str, args: &[String]) -> bool {
    COLOR_AUTO_PROGRAMS.contains(&program) && !args.iter().any(|arg| arg.starts_with("--color"))
}

#[cfg(not(target_os = "linux"))]
fn wants_color_flag(_program: &str, _args: &[String]) -> bool {
    false
}

/// Look like an interactive color terminal, but never page or prompt:
/// nobody can type into this terminal.
pub(super) fn display_env(builder: &mut CommandBuilder, cols: u16) {
    builder.env("TERM", "xterm-256color");
    builder.env("COLUMNS", cols.to_string());
    builder.env("LINES", ROWS.to_string());
    builder.env("CLICOLOR", "1");
    builder.env_remove("NO_COLOR");
    builder.env("PAGER", "cat");
    builder.env("GIT_PAGER", "cat");
    builder.env("GIT_TERMINAL_PROMPT", "0");
}

/// What an agent's command runs with besides: no push to a remote (they
/// go through the merge queue), the build-job limit, and the cloud build
/// and vault settings. It runs without the desktop supervisor's
/// variables ([`aura_exec_traits::supervisor_env`]), so a test it runs
/// doesn't take itself for the supervised app.
fn agent_env(builder: &mut CommandBuilder) {
    for name in aura_exec_traits::supervisor_env::supervisor_vars() {
        builder.env_remove(name);
    }
    for (key, value) in super::push_guard::PUSH_BLOCK_ENV {
        builder.env(key, value);
    }
    if let Some(jobs) = super::spawn::build_jobs_limit() {
        builder.env(super::spawn::BUILD_JOBS_VAR, jobs);
    }
    for (key, value) in crate::build_env::cloud_build_env() {
        builder.env(key, value);
    }
    for (key, value) in crate::build_env::vault_env() {
        builder.env(key, value);
    }
}

fn read_until_closed(mut reader: Box<dyn Read + Send>, tx: &mpsc::Sender<Vec<u8>>) {
    let mut buf = [0u8; 8192];
    loop {
        // Linux reports EIO once the last program holding the terminal exits.
        match reader.read(&mut buf) {
            Ok(0) | Err(_) => return,
            Ok(n) => {
                if tx.send(buf[..n].to_vec()).is_err() {
                    return;
                }
            }
        }
    }
}

fn wait_capturing(
    child: &mut (dyn Child + Send + Sync),
    rx: &mpsc::Receiver<Vec<u8>>,
    captured: &mut Vec<u8>,
    timeout_ms: u64,
    stop: &Registration,
    live: &LiveOutput,
) -> Result<portable_pty::ExitStatus, ToolError> {
    let timeout = Duration::from_millis(timeout_ms);
    let start = Instant::now();
    loop {
        live.tick();
        match child.try_wait() {
            Ok(Some(status)) => return Ok(status),
            Ok(None) => {}
            Err(e) => {
                return Err(ToolError::CommandFailed(format!(
                    "Failed to wait for command: {e}"
                )))
            }
        }
        if stop.overdue() {
            if let Ok(status) = kill_tree(child) {
                return Ok(status);
            }
        }
        if start.elapsed() > timeout {
            let _ = kill_tree(child);
            return Err(ToolError::CommandFailed(
                "Command timed out: Process timed out".into(),
            ));
        }
        match rx.recv_timeout(Duration::from_millis(10)) {
            Ok(chunk) => {
                live.push(&chunk);
                capture(captured, &chunk);
            }
            Err(mpsc::RecvTimeoutError::Timeout) => {}
            Err(mpsc::RecvTimeoutError::Disconnected) => {
                std::thread::sleep(Duration::from_millis(10));
            }
        }
    }
}

fn capture(captured: &mut Vec<u8>, chunk: &[u8]) {
    let room = MAX_CAPTURE_BYTES.saturating_sub(captured.len());
    captured.extend_from_slice(&chunk[..chunk.len().min(room)]);
}

/// The program leads its own session, so its pid is also the process
/// group of everything it started.
fn kill_tree(child: &mut (dyn Child + Send + Sync)) -> std::io::Result<portable_pty::ExitStatus> {
    #[cfg(unix)]
    if let Some(pid) = child.process_id() {
        let _ = std::process::Command::new("kill")
            .args(["-KILL", "--", &format!("-{pid}")])
            .status();
    }
    let _ = child.kill();
    let start = Instant::now();
    loop {
        match child.try_wait() {
            Ok(Some(status)) => return Ok(status),
            Ok(None) if start.elapsed() < Duration::from_millis(500) => {
                std::thread::sleep(Duration::from_millis(10));
            }
            Ok(None) => {
                return Err(std::io::Error::new(
                    std::io::ErrorKind::TimedOut,
                    "process did not exit",
                ));
            }
            Err(e) => return Err(e),
        }
    }
}

/// Turn raw terminal output into plain lines: `\r\n` becomes `\n`, and a
/// line redrawn with `\r` (progress bars) keeps only its final text.
fn normalize_terminal_output(raw: &str) -> String {
    raw.split('\n')
        .map(|line| {
            let line = line.trim_end_matches('\r');
            line.rsplit('\r').next().unwrap_or(line)
        })
        .collect::<Vec<_>>()
        .join("\n")
}

#[cfg(test)]
mod tests;
