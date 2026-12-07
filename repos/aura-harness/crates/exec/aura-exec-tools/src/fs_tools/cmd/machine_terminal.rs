//! A line the user typed in a terminal whose shell is on another machine
//! (a cloud agent's), run as one shell session the way
//! [`super::user_terminal`] runs a line here.
//!
//! The machine runs one command at a time and keeps nothing between
//! them, so a [`MachineLine`] carries the session with it: the folder
//! and the exported variables the terminal's last line ended with go to
//! the machine as a script on stdin, and come back after the line in its
//! stdout, behind a marker of this run's own. [`MachineLine::finish`]
//! reads them back into a [`UserCommandRun`], as a local run reports
//! them, so the caller keeps them the same way. A line that ends its
//! shell (`exit`, `exec`) prints no marker and reports neither.
//!
//! The variables may hold secrets the user exported: they travel only
//! in stdin, never in the command line a machine may log, and the script
//! holding them is a file readable by the machine's user alone that the
//! shell removes as soon as it starts reading it.

use super::shell_env::ShellEnv;
use super::user_terminal::UserCommandRun;
use std::path::{Path, PathBuf};

/// The command that runs a line's script: it saves stdin, the script, to
/// a private temp file and runs it in the machine user's `$SHELL` when
/// that is a POSIX shell, else `/bin/sh`, with stdin from nowhere, so a
/// program waiting for input ends rather than waits. `{ENV}` is where a
/// line with variables of its own clears the machine's first.
const LAUNCHER: &str = "__aura_f=$(mktemp) && cat >\"$__aura_f\" && { \
case \"${SHELL##*/}\" in bash|zsh|sh|dash|ksh) __aura_sh=\"$SHELL\" ;; *) __aura_sh=/bin/sh ;; esac; \
{ENV}\"$__aura_sh\" \"$__aura_f\" </dev/null; __aura_s=$?; rm -f \"$__aura_f\"; exit $__aura_s; }";

/// A line to run on a machine, with the session it runs in.
#[derive(Clone, PartialEq, Eq)]
pub struct MachineLine {
    /// The command the machine runs; it holds no value of the session
    command: String,
    /// What the command reads on stdin: the script that runs the line
    script: Vec<u8>,
    /// What the script prints between the line's output and the state
    /// it ended in
    marker: String,
}

impl std::fmt::Debug for MachineLine {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        // The script holds the variables, which may be secrets.
        f.debug_struct("MachineLine")
            .field("command", &self.command)
            .finish_non_exhaustive()
    }
}

impl MachineLine {
    /// `line`, to run in `cwd` (the machine's project folder when `None`
    /// or gone) with exactly the variables of `env` (the machine's own
    /// when `None`).
    #[must_use]
    pub fn new(line: &str, cwd: Option<&Path>, env: Option<&ShellEnv>) -> Self {
        let marker = format!("__aura_terminal_{}__", uuid::Uuid::new_v4().simple());
        let clear = if env.is_some() { "command env -i " } else { "" };
        Self {
            command: LAUNCHER.replace("{ENV}", clear),
            script: script(line, cwd, env, &marker),
            marker,
        }
    }

    /// The command to run on the machine, in its project folder.
    #[must_use]
    pub fn command(&self) -> &str {
        &self.command
    }

    /// What to give [`Self::command`] on stdin.
    #[must_use]
    pub fn stdin(&self) -> Vec<u8> {
        self.script.clone()
    }

    /// What the line did, from what the machine's command ended with:
    /// what it printed (its stdout up to the marker, then `stderr`), and
    /// the folder and variables after the marker.
    #[must_use]
    pub fn finish(&self, exit_code: i32, stdout: &[u8], stderr: &str) -> UserCommandRun {
        let at = find_last(stdout, self.marker.as_bytes());
        let printed = at.map_or(stdout, |at| &stdout[..at]);
        let state = at.map(|at| &stdout[at + self.marker.len()..]);
        let (cwd, env) = state.map(ended_in).unwrap_or_default();
        UserCommandRun {
            output: joined(printed, stderr),
            exit_code,
            stopped: false,
            cwd,
            env,
        }
    }
}

/// The script that runs `line` in `cwd` with `env` exported, then prints
/// `marker`, the folder it ended in, a NUL and `env -0`. It removes
/// itself first: the shell has it open by then.
fn script(line: &str, cwd: Option<&Path>, env: Option<&ShellEnv>, marker: &str) -> Vec<u8> {
    let mut script = b"rm -f -- \"$0\"\n".to_vec();
    if let Some(cwd) = cwd {
        script.extend_from_slice(b"cd -- ");
        script.extend_from_slice(&super::shell_env::quoted(cwd.as_os_str()));
        script.extend_from_slice(b" 2>/dev/null\n");
    }
    if let Some(env) = env {
        script.extend_from_slice(&env.exports());
    }
    script.extend_from_slice(
        format!(
            "{line}\n__aura_status=$?\nprintf '%s' '{marker}'\npwd\nprintf '\\0'\n\
command env -0 2>/dev/null\nexit $__aura_status\n"
        )
        .as_bytes(),
    );
    script
}

/// The folder and variables in `state`: `pwd`'s line, a NUL, then the
/// output of `env -0`.
fn ended_in(state: &[u8]) -> (Option<PathBuf>, Option<ShellEnv>) {
    let (dir, vars) = match state.iter().position(|byte| *byte == 0) {
        Some(at) => (&state[..at], Some(&state[at + 1..])),
        None => (state, None),
    };
    let dir = String::from_utf8_lossy(dir);
    let dir = dir.trim_end_matches(['\n', '\r']);
    let cwd = (!dir.is_empty()).then(|| PathBuf::from(dir));
    (cwd, vars.and_then(ShellEnv::parse))
}

/// Where `needle` last starts in `haystack`.
fn find_last(haystack: &[u8], needle: &[u8]) -> Option<usize> {
    if needle.is_empty() || haystack.len() < needle.len() {
        return None;
    }
    (0..=haystack.len() - needle.len())
        .rev()
        .find(|at| haystack[*at..].starts_with(needle))
}

/// `stdout` then `stderr`, as a terminal shows both.
fn joined(stdout: &[u8], stderr: &str) -> String {
    let mut output = String::from_utf8_lossy(stdout).into_owned();
    if !stderr.is_empty() {
        if !output.is_empty() && !output.ends_with('\n') {
            output.push('\n');
        }
        output.push_str(stderr);
        output.push('\n');
    }
    output
}
