//! The user's own terminal: a line the user typed, run in their shell in
//! the folder the terminal is in.
//!
//! This is not an agent's `run_command`: the user is the one typing, so
//! no allowlist, sandbox, push guard or write confinement applies, and
//! shell builtins such as `cd` work. Each line runs as `<shell> -c` in a
//! pseudo-terminal (the user's `$SHELL` when it is a POSIX shell, else
//! `sh`), without reading rc files, which may start programs that wait
//! for a person (`exec tmux`). After the line the shell writes the
//! folder it ended in to a file of its own, which
//! [`UserCommandRun::cwd`] reports, so the caller can run the next line
//! there and `cd` carries over. Exported variables do not.
//!
//! The command registers under [`UserCommand::owner`], so
//! [`super::stop_commands`] for that agent stops it.

use super::live::LiveOutput;
use super::pty::{display_env, run_in_pty};
use super::ProcessTags;
use crate::error::ToolError;
use portable_pty::CommandBuilder;
use std::path::{Path, PathBuf};
use std::time::Duration;

/// Environment variable naming the file the shell writes its folder to.
const CWD_FILE_VAR: &str = "AURA_TERMINAL_CWD_FILE";

/// Shells that take `-c` and run the wrapper script as written.
const POSIX_SHELLS: &[&str] = &["bash", "zsh", "sh", "dash", "ksh"];

/// A line the user typed in a terminal.
#[derive(Debug, Clone)]
pub struct UserCommand {
    /// The line, as typed
    pub line: String,
    /// The folder it runs in
    pub cwd: PathBuf,
    /// Width of the terminal it runs in
    pub cols: u16,
    /// How long it may run before it is killed
    pub timeout: Duration,
    /// Hex id of the agent whose chat the terminal is in, which
    /// [`super::stop_commands`] stops it by
    pub owner: String,
    /// Where its output goes while it runs
    pub output: LiveOutput,
}

/// What a [`UserCommand`] did.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct UserCommandRun {
    /// What it printed, stdout and stderr merged, ANSI styling kept
    pub output: String,
    /// Its exit code (`-1` when it has none)
    pub exit_code: i32,
    /// Whether the user stopped it
    pub stopped: bool,
    /// The folder the shell ended in; `None` when the line ended the
    /// shell early (`exit`) or this platform doesn't track it
    pub cwd: Option<PathBuf>,
}

/// Run `command` to its end. Blocking: call it off the async runtime.
///
/// # Errors
/// The folder doesn't exist, no pseudo-terminal could be opened, the
/// shell couldn't be started, or the line ran past its timeout.
pub fn run_user_command(command: &UserCommand) -> Result<UserCommandRun, ToolError> {
    if !command.cwd.is_dir() {
        return Err(ToolError::CommandFailed(format!(
            "the terminal's folder {} does not exist",
            command.cwd.display()
        )));
    }
    let cwd_file = CwdFile::new();
    let mut builder = shell_builder(&command.line, &cwd_file.path);
    builder.cwd(&command.cwd);
    display_env(&mut builder, command.cols);
    let tags = ProcessTags {
        agent_id: Some(command.owner.clone()),
        output: command.output.clone(),
        ..ProcessTags::default()
    };
    let timeout_ms = u64::try_from(command.timeout.as_millis()).unwrap_or(u64::MAX);
    let finished = run_in_pty(builder, &command.line, command.cols, timeout_ms, &tags)
        .ok_or_else(|| ToolError::CommandFailed("no pseudo-terminal could be opened".into()))??;
    Ok(UserCommandRun {
        output: finished.output(),
        exit_code: finished.exit_code(),
        stopped: finished.stop.stopped_at().is_some(),
        cwd: cwd_file.read(),
    })
}

/// The shell that runs `line`, writing the folder it ends in to
/// `cwd_file`.
#[cfg(not(windows))]
fn shell_builder(line: &str, cwd_file: &Path) -> CommandBuilder {
    let mut builder = CommandBuilder::new(pick_shell(std::env::var("SHELL").ok().as_deref()));
    builder.args(["-c", &wrapper_script(line)]);
    builder.env(CWD_FILE_VAR, cwd_file);
    builder
}

#[cfg(windows)]
fn shell_builder(line: &str, _cwd_file: &Path) -> CommandBuilder {
    let mut builder = CommandBuilder::new("cmd.exe");
    builder.args(["/C", line]);
    builder
}

/// `line`, keeping its exit status, followed by writing the folder the
/// shell is in to the file [`CWD_FILE_VAR`] names. On Linux the programs
/// distros alias to color their output do so here too.
fn wrapper_script(line: &str) -> String {
    format!(
        "{}{line}\n__aura_status=$?\npwd >\"${CWD_FILE_VAR}\" 2>/dev/null\nexit $__aura_status\n",
        color_functions()
    )
}

#[cfg(target_os = "linux")]
fn color_functions() -> String {
    super::pty::COLOR_AUTO_PROGRAMS
        .iter()
        .map(|program| format!("{program}() {{ command {program} --color=auto \"$@\"; }}\n"))
        .collect()
}

#[cfg(not(target_os = "linux"))]
fn color_functions() -> String {
    String::new()
}

/// The shell to run lines with: `shell` (the user's `$SHELL`) when it is
/// a POSIX shell, else `sh`.
pub(super) fn pick_shell(shell: Option<&str>) -> String {
    shell
        .filter(|shell| {
            Path::new(shell)
                .file_name()
                .and_then(|name| name.to_str())
                .is_some_and(|name| POSIX_SHELLS.contains(&name))
        })
        .unwrap_or("sh")
        .to_string()
}

/// A file of this run's own for the shell's folder, removed when dropped.
struct CwdFile {
    path: PathBuf,
}

impl CwdFile {
    fn new() -> Self {
        let name = format!("aura-terminal-{}.cwd", uuid::Uuid::new_v4().simple());
        Self {
            path: std::env::temp_dir().join(name),
        }
    }

    /// The folder the shell wrote, when it wrote one that exists.
    fn read(&self) -> Option<PathBuf> {
        let text = std::fs::read_to_string(&self.path).ok()?;
        let dir = PathBuf::from(text.trim_end_matches(['\n', '\r']));
        (!dir.as_os_str().is_empty() && dir.is_dir()).then_some(dir)
    }
}

impl Drop for CwdFile {
    fn drop(&mut self) {
        // Missing when the shell never wrote it; nothing to clean up then.
        let _ = std::fs::remove_file(&self.path);
    }
}
