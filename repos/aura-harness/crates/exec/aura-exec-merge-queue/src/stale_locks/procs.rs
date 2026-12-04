//! Whether a git process works in a repo, from `/proc` (Linux only).

use std::path::{Path, PathBuf};

/// A process as `/proc` shows it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct Process<'a> {
    /// Its name (`/proc/<pid>/comm`)
    pub comm: &'a str,
    /// Its state letter (`/proc/<pid>/stat`): `Z` for a zombie
    pub state: char,
    /// Its working folder (`/proc/<pid>/cwd`)
    pub cwd: &'a Path,
}

/// Whether `process` is git at work under one of `roots`: `git`, its
/// helpers (`git-remote-https`) and a gc it left behind, but no zombie.
pub(super) fn is_live_git(process: &Process<'_>, roots: &[PathBuf]) -> bool {
    process.comm.starts_with("git")
        && process.state != 'Z'
        && roots.iter().any(|root| process.cwd.starts_with(root))
}

/// One git process at work under `roots`, if any.
///
/// # Errors
/// Processes can't be listed here.
#[cfg(target_os = "linux")]
pub(super) fn live_git_in(roots: &[PathBuf]) -> std::io::Result<Option<u32>> {
    for entry in std::fs::read_dir("/proc")?.flatten() {
        let Some(pid) = entry
            .file_name()
            .to_str()
            .and_then(|n| n.parse::<u32>().ok())
        else {
            continue;
        };
        if is_live_git_pid(&entry.path(), roots) {
            return Ok(Some(pid));
        }
    }
    Ok(None)
}

/// Whether the process at `/proc/<pid>` is live git under `roots`. One
/// gone meanwhile, or another user's (whose folder can't be read), isn't.
#[cfg(target_os = "linux")]
fn is_live_git_pid(proc_dir: &Path, roots: &[PathBuf]) -> bool {
    let Ok(comm) = std::fs::read_to_string(proc_dir.join("comm")) else {
        return false;
    };
    if !comm.starts_with("git") {
        return false;
    }
    let Some(state) = std::fs::read_to_string(proc_dir.join("stat"))
        .ok()
        .and_then(|stat| state_of(&stat))
    else {
        return false;
    };
    let Ok(cwd) = std::fs::read_link(proc_dir.join("cwd")) else {
        return false;
    };
    let process = Process {
        comm: comm.trim_end(),
        state,
        cwd: &cwd,
    };
    is_live_git(&process, roots)
}

/// The state letter of a `/proc/<pid>/stat` line: the field after the
/// name, which is in parentheses and may hold any of them.
pub(super) fn state_of(stat: &str) -> Option<char> {
    let (_, rest) = stat.rsplit_once(')')?;
    rest.trim_start().chars().next()
}

/// Processes can't be listed on this platform.
///
/// # Errors
/// Always.
#[cfg(not(target_os = "linux"))]
pub(super) fn live_git_in(_roots: &[PathBuf]) -> std::io::Result<Option<u32>> {
    Err(std::io::ErrorKind::Unsupported.into())
}
