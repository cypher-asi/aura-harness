//! Running a spawned command to completion: threshold waits, hard
//! timeouts that kill the whole process group, and capped pipe reads.
//!
//! The timeout covers the read after the process exits. A background
//! process that still holds a pipe used to keep that read open with no
//! deadline, so a command could sit for minutes past the timeout it was
//! given.

use super::live::LiveOutput;
use super::output::{
    output_to_tool_result, output_to_tool_result_with_program, truncate_output,
    STDERR_TRUNCATE_LIMIT, STDOUT_TRUNCATE_LIMIT,
};
use super::spawn::{cmd_spawn, cmd_spawn_shell_script, spawn_program};
use super::stop::Registration;
use super::{ProcessTags, ThresholdResult};
use crate::error::ToolError;
use crate::sandbox::Sandbox;
use aura_core_types::ToolResult;
use tracing::instrument;

/// Run a command with threshold-based execution.
///
/// This waits for the command to complete up to `sync_threshold_ms`.
/// - If the command completes within the threshold, returns `ThresholdResult::Completed`
/// - If the command is still running after the threshold, returns `ThresholdResult::Pending`
///   with the child handle for async tracking
///
/// The command is spawned directly (no shell wrapping); see [`cmd_spawn`].
#[instrument(skip(sandbox), fields(program = %program))]
pub fn cmd_run_with_threshold(
    sandbox: &Sandbox,
    program: &str,
    args: &[String],
    cwd: Option<&str>,
    sync_threshold_ms: u64,
) -> Result<(ThresholdResult, String), ToolError> {
    use std::time::Duration;

    let (child, full_command) = cmd_spawn(sandbox, program, args, cwd)?;

    let result = wait_with_threshold(child, Duration::from_millis(sync_threshold_ms));
    Ok((result, full_command))
}

/// Run a command synchronously with a timeout.
///
/// Spawns directly (no shell). Use `cmd_run_with_threshold` for
/// async-capable execution.
#[cfg(test)]
#[instrument(skip(sandbox), fields(program = %program))]
pub fn cmd_run(
    sandbox: &Sandbox,
    program: &str,
    args: &[String],
    cwd: Option<&str>,
    timeout_ms: u64,
) -> Result<ToolResult, ToolError> {
    run_program(
        sandbox,
        program,
        args,
        cwd,
        timeout_ms,
        &ProcessTags::default(),
    )
}

/// [`cmd_run`] with `tags` in the environment.
pub(super) fn run_program(
    sandbox: &Sandbox,
    program: &str,
    args: &[String],
    cwd: Option<&str>,
    timeout_ms: u64,
    tags: &ProcessTags,
) -> Result<ToolResult, ToolError> {
    use std::time::Duration;

    let (child, _full_command) = spawn_program(sandbox, program, args, cwd, tags)?;
    let timeout = Duration::from_millis(timeout_ms);
    let stop = Registration::new(tags, Some(child.id()), timeout);
    let waited = wait_with_hard_timeout(child, timeout, &stop, &tags.output);

    finish_wait(&stop, waited, |output| {
        output_to_tool_result_with_program(output, Some(program), args)
    })
}

/// Run a raw shell script synchronously with a timeout.
///
/// See [`cmd_spawn_shell_script`] — the caller is responsible for
/// enforcing `ToolConfig::command.allowed_shell_scripts`
/// before invoking this.
pub(super) fn cmd_run_shell_script(
    sandbox: &Sandbox,
    shell_script: &str,
    cwd: Option<&str>,
    timeout_ms: u64,
    tags: &ProcessTags,
) -> Result<ToolResult, ToolError> {
    use std::time::Duration;

    let (child, _display) = cmd_spawn_shell_script(sandbox, shell_script, cwd, tags)?;
    let timeout = Duration::from_millis(timeout_ms);
    let stop = Registration::new(tags, Some(child.id()), timeout);
    let waited = wait_with_hard_timeout(child, timeout, &stop, &tags.output);

    finish_wait(&stop, waited, output_to_tool_result)
}

/// Wait for a child process with a threshold.
///
/// If the process completes within the threshold, returns `ThresholdResult::Completed`.
/// If the process is still running after the threshold, returns `ThresholdResult::Pending`
/// with the child handle intact (NOT killed).
fn wait_with_threshold(
    mut child: std::process::Child,
    threshold: std::time::Duration,
) -> ThresholdResult {
    use std::thread;
    use std::time::Instant;

    let start = Instant::now();
    loop {
        if let Ok(Some(status)) = child.try_wait() {
            let none = LiveOutput::default();
            let stdout = (child.stdout.take()).map_or_else(Vec::new, |s| read_capped(s, &none));
            let stderr = (child.stderr.take()).map_or_else(Vec::new, |s| read_capped(s, &none));
            return ThresholdResult::Completed(std::process::Output {
                status,
                stdout,
                stderr,
            });
        } else if start.elapsed() > threshold {
            return ThresholdResult::Pending(child);
        }
        thread::sleep(std::time::Duration::from_millis(10));
    }
}

/// A finished wait, or why it stopped short of the process ending cleanly.
enum WaitFail {
    Io(std::io::Error),
    TimedOut(TimedOut),
}

/// The process did not finish within its timeout. `output` is what it
/// printed before then. `held_open` means the process itself had exited
/// and a process it started was still holding a pipe.
struct TimedOut {
    output: std::process::Output,
    held_open: bool,
}

impl WaitFail {
    fn into_tool_error(self) -> ToolError {
        match self {
            Self::Io(e) => ToolError::CommandFailed(format!("Command timed out: {e}")),
            Self::TimedOut(timed) => timeout_message(&timed),
        }
    }
}

/// What the model is told when a command passes its timeout.
fn timeout_message(timed: &TimedOut) -> ToolError {
    let mut msg = String::from("Command timed out: Process timed out");
    if timed.held_open {
        msg.push_str(
            ". A process it started is still holding its output. Start a server or watcher \
             with background: true",
        );
    }
    push_output(&mut msg, &timed.output.stdout, STDOUT_TRUNCATE_LIMIT);
    push_output(&mut msg, &timed.output.stderr, STDERR_TRUNCATE_LIMIT);
    ToolError::CommandFailed(msg)
}

/// Append `bytes` to `msg` when it has text, truncated to `limit`.
fn push_output(msg: &mut String, bytes: &[u8], limit: usize) {
    let text = String::from_utf8_lossy(bytes);
    if text.trim().is_empty() {
        return;
    }
    msg.push('\n');
    msg.push_str(&truncate_output(text.trim_end(), limit));
}

/// Map a finished wait onto a tool result, noting a command the user stopped.
fn finish_wait(
    stop: &Registration,
    waited: Result<std::process::Output, WaitFail>,
    to_result: impl FnOnce(std::process::Output) -> Result<ToolResult, ToolError>,
) -> Result<ToolResult, ToolError> {
    match waited {
        Ok(output) => to_result(output).map(|result| stop.annotate(result)),
        Err(fail) => Err(fail.into_tool_error()),
    }
}

/// Bytes of a pipe's output kept from its start, and as many from its
/// end; the middle of a runaway program's output is dropped as it is
/// read, so many agents' builds can't fill memory.
pub(super) const PIPE_KEEP_BYTES: usize = 512 * 1024;

/// Output kept from a pipe: its start, its end, and how much was cut
/// between them.
#[derive(Default)]
struct Kept {
    head: Vec<u8>,
    tail: std::collections::VecDeque<u8>,
    cut: usize,
}

impl Kept {
    fn push(&mut self, mut bytes: &[u8]) {
        if self.head.len() < PIPE_KEEP_BYTES {
            let room = (PIPE_KEEP_BYTES - self.head.len()).min(bytes.len());
            self.head.extend_from_slice(&bytes[..room]);
            bytes = &bytes[room..];
        }
        self.tail.extend(bytes);
        if self.tail.len() > PIPE_KEEP_BYTES {
            let over = self.tail.len() - PIPE_KEEP_BYTES;
            self.tail.drain(..over);
            self.cut += over;
        }
    }

    fn finish(self) -> Vec<u8> {
        let mut head = self.head;
        if self.cut > 0 {
            let cut = self.cut;
            head.extend_from_slice(
                format!("\n... ({cut} bytes of output dropped) ...\n").as_bytes(),
            );
        }
        head.extend(self.tail);
        head
    }
}

/// Read `pipe` to its end, keeping its first and last [`PIPE_KEEP_BYTES`]
/// and a line saying how much was cut between them. `live` is shown every
/// chunk as it is read.
pub(super) fn read_capped<R: std::io::Read>(mut pipe: R, live: &LiveOutput) -> Vec<u8> {
    let mut kept = Kept::default();
    let mut chunk = [0u8; 64 * 1024];
    loop {
        let n = match pipe.read(&mut chunk) {
            Ok(0) => break,
            Ok(n) => n,
            Err(e) if e.kind() == std::io::ErrorKind::Interrupted => continue,
            Err(_) => break,
        };
        live.push(&chunk[..n]);
        kept.push(&chunk[..n]);
    }
    kept.finish()
}

/// How long to keep reading after the process is dead, or after a stop,
/// for output still in the pipe. Past this, a pipe a background process
/// still holds is given up.
const READER_GRACE: std::time::Duration = std::time::Duration::from_millis(200);

/// Wait for a child process with a hard timeout (kills on timeout).
///
/// The deadline covers the whole wait, including reading output after the
/// process exits. A background process that still holds a pipe does not
/// keep the call open: at the deadline the process group is killed and
/// the call returns what was printed so far. A child the user stopped
/// through `stop` is killed once its grace runs out, and its output so
/// far returned. `live` is shown the output as it arrives.
fn wait_with_hard_timeout(
    mut child: std::process::Child,
    timeout: std::time::Duration,
    stop: &Registration,
    live: &LiveOutput,
) -> Result<std::process::Output, WaitFail> {
    use std::sync::{Arc, Mutex};
    use std::time::Instant;

    let stdout_kept = Arc::new(Mutex::new(Kept::default()));
    let stderr_kept = Arc::new(Mutex::new(Kept::default()));
    // Read both pipes while waiting: a child that fills a pipe buffer
    // (about 64 KB) blocks on write and would never exit.
    let stdout = child
        .stdout
        .take()
        .map(|pipe| spawn_reader(pipe, live.clone(), Arc::clone(&stdout_kept)));
    let stderr = child
        .stderr
        .take()
        .map(|pipe| spawn_reader(pipe, live.clone(), Arc::clone(&stderr_kept)));

    let watched = watch_child(
        &mut child,
        Instant::now() + timeout,
        stop,
        live,
        stdout.as_ref(),
        stderr.as_ref(),
    )?;
    // A reader still blocked on a pipe a background process kept is left
    // to drain it. Joining it would wait for that process.
    finish_reader(stdout);
    finish_reader(stderr);
    live.finish();

    let output = std::process::Output {
        status: watched.status.unwrap_or_else(killed_status),
        stdout: take_kept(&stdout_kept),
        stderr: take_kept(&stderr_kept),
    };
    if watched.timed_out && stop.stopped_at().is_none() {
        return Err(WaitFail::TimedOut(TimedOut {
            output,
            held_open: watched.held_open,
        }));
    }
    Ok(output)
}

struct Watched {
    status: Option<std::process::ExitStatus>,
    timed_out: bool,
    held_open: bool,
}

/// Poll `child` until it and its pipes are done, it is stopped, or
/// `deadline` passes.
fn watch_child(
    child: &mut std::process::Child,
    deadline: std::time::Instant,
    stop: &Registration,
    live: &LiveOutput,
    stdout: Option<&std::thread::JoinHandle<()>>,
    stderr: Option<&std::thread::JoinHandle<()>>,
) -> Result<Watched, WaitFail> {
    use std::time::Instant;

    let mut status = None;
    let mut gave_up: Option<Instant> = None;
    loop {
        if status.is_none() {
            match child.try_wait() {
                Ok(Some(exited)) => status = Some(exited),
                Ok(None) => {}
                Err(e) => return Err(WaitFail::Io(e)),
            }
        }
        live.tick();
        let pipes_closed = reader_finished(stdout) && reader_finished(stderr);
        if status.is_some() && pipes_closed {
            return Ok(Watched {
                status,
                timed_out: false,
                held_open: false,
            });
        }
        if stop.overdue() {
            end_group(child);
            if status.is_none() {
                status = child.try_wait().ok().flatten();
            }
            gave_up.get_or_insert_with(Instant::now);
        }
        if Instant::now() > deadline {
            return Ok(deadline_hit(child, status, pipes_closed));
        }
        if gave_up.is_some_and(|at| at.elapsed() > READER_GRACE) {
            return Ok(Watched {
                status,
                timed_out: false,
                held_open: false,
            });
        }
        std::thread::sleep(std::time::Duration::from_millis(10));
    }
}

/// The deadline passed. Kill whatever of the process group is still
/// running and say whether a leftover process was holding the pipes.
fn deadline_hit(
    child: &mut std::process::Child,
    mut status: Option<std::process::ExitStatus>,
    pipes_closed: bool,
) -> Watched {
    let held_open = status.is_some() && !pipes_closed;
    if status.is_none() {
        end_group(child);
        status = child.try_wait().ok().flatten();
    } else if !pipes_closed {
        signal_group(child.id());
    }
    Watched {
        status,
        timed_out: true,
        held_open,
    }
}

/// Whether `reader` has finished, or there was no pipe.
fn reader_finished(reader: Option<&std::thread::JoinHandle<()>>) -> bool {
    reader.is_none_or(std::thread::JoinHandle::is_finished)
}

/// Wait out [`READER_GRACE`] for `reader` to finish. One still blocked,
/// on a pipe a background process kept, is left to drain it: joining
/// would wait for that process. What it keeps is capped.
fn finish_reader(reader: Option<std::thread::JoinHandle<()>>) {
    let Some(reader) = reader else {
        return;
    };
    let start = std::time::Instant::now();
    while !reader.is_finished() && start.elapsed() < READER_GRACE {
        std::thread::sleep(std::time::Duration::from_millis(10));
    }
    if reader.is_finished() {
        let _ = reader.join();
    }
}

fn take_kept(kept: &std::sync::Mutex<Kept>) -> Vec<u8> {
    std::mem::take(
        &mut *kept
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner),
    )
    .finish()
}

/// Read `pipe` to its end into `kept`, showing each chunk on `live`.
fn spawn_reader<R>(
    pipe: R,
    live: LiveOutput,
    kept: std::sync::Arc<std::sync::Mutex<Kept>>,
) -> std::thread::JoinHandle<()>
where
    R: std::io::Read + Send + 'static,
{
    std::thread::spawn(move || {
        let mut pipe = pipe;
        let mut chunk = [0u8; 64 * 1024];
        loop {
            let n = match pipe.read(&mut chunk) {
                Ok(0) => return,
                Ok(n) => n,
                Err(e) if e.kind() == std::io::ErrorKind::Interrupted => continue,
                Err(_) => return,
            };
            live.push(&chunk[..n]);
            kept.lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner)
                .push(&chunk[..n]);
        }
    })
}

/// Kill `child`'s process group and wait briefly for it to exit. Never
/// blocks on a process that will not die.
fn end_group(child: &mut std::process::Child) {
    signal_group(child.id());
    let _ = child.kill();
    for _ in 0..50 {
        match child.try_wait() {
            Ok(Some(_)) | Err(_) => return,
            Ok(None) => std::thread::sleep(std::time::Duration::from_millis(10)),
        }
    }
}

/// `SIGKILL` the process group `pid` leads. The leader may already have
/// exited; members it left behind still get the signal.
fn signal_group(pid: u32) {
    #[cfg(unix)]
    {
        let _ = std::process::Command::new("kill")
            .args(["-KILL", "--", &format!("-{pid}")])
            .stdout(std::process::Stdio::null())
            .stderr(std::process::Stdio::null())
            .status();
    }
    #[cfg(not(unix))]
    {
        let _ = pid;
    }
}

/// Status for a process that was killed and could not be reaped.
fn killed_status() -> std::process::ExitStatus {
    #[cfg(unix)]
    {
        std::os::unix::process::ExitStatusExt::from_raw(9)
    }
    #[cfg(not(unix))]
    {
        std::os::windows::process::ExitStatusExt::from_raw(1)
    }
}
