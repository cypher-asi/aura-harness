//! What `/proc` says of a process: when it started, whether it still
//! runs, and what its threads wait on. Linux only; elsewhere the answers
//! are the cautious ones (`None`, `null`, and alive as far as a signal
//! can tell).

use serde_json::{json, Value};
use std::collections::BTreeMap;
use std::path::PathBuf;

/// The `/proc` folder of `pid`, or of this process.
fn proc_dir(pid: Option<u32>) -> PathBuf {
    match pid {
        Some(pid) => PathBuf::from(format!("/proc/{pid}")),
        None => PathBuf::from("/proc/self"),
    }
}

/// The fields of a `stat` line after the name in brackets, which may
/// itself hold spaces and brackets: the state first.
fn after_name(stat: &str) -> Option<std::str::SplitWhitespace<'_>> {
    let (_, rest) = stat.rsplit_once(')')?;
    Some(rest.split_whitespace())
}

/// The state letter of a `stat` line.
pub(crate) fn state_in(stat: &str) -> Option<char> {
    after_name(stat)?.next()?.chars().next()
}

/// The start time (field 22, in clock ticks since boot) of a `stat`
/// line.
pub(crate) fn start_ticks_in(stat: &str) -> Option<u64> {
    // Field 3, the state, is the first after the name.
    after_name(stat)?.nth(22 - 3)?.parse().ok()
}

fn stat_of(pid: Option<u32>) -> Option<String> {
    std::fs::read_to_string(proc_dir(pid).join("stat")).ok()
}

/// When `pid` (or this process) started, in clock ticks since boot.
#[must_use]
pub fn start_ticks(pid: Option<u32>) -> Option<u64> {
    start_ticks_in(&stat_of(pid)?)
}

/// The kernel's state letter for `pid`: `R`, `S`, `D` (uninterruptible,
/// which even SIGKILL waits on), `Z`.
#[must_use]
pub fn proc_state(pid: u32) -> Option<char> {
    state_in(&stat_of(Some(pid))?)
}

/// Whether `pid` still runs and is the process that started at
/// `start_ticks` (when known): an ended process, a zombie or another
/// process given the same pid is not.
#[must_use]
pub fn is_alive(pid: u32, start_ticks: Option<u64>) -> bool {
    if cfg!(target_os = "linux") {
        let Some(stat) = stat_of(Some(pid)) else {
            return false;
        };
        let ended = matches!(state_in(&stat), Some('Z' | 'X') | None);
        let same = start_ticks.is_none_or(|ticks| start_ticks_in(&stat) == Some(ticks));
        !ended && same
    } else {
        signal_reaches(pid)
    }
}

#[cfg(unix)]
fn signal_reaches(pid: u32) -> bool {
    i32::try_from(pid)
        .ok()
        .and_then(rustix::process::Pid::from_raw)
        .is_some_and(|pid| rustix::process::test_kill_process(pid).is_ok())
}

#[cfg(not(unix))]
fn signal_reaches(_pid: u32) -> bool {
    false
}

/// The threads of `pid` (or this process), grouped by name, state and
/// the kernel function each waits in (`wchan`): `pipe_write` or
/// `n_tty_write` on a stuck terminal, `futex_wait_queue` on a lock.
/// `null` where there is no `/proc`.
#[must_use]
pub fn threads_of(pid: Option<u32>) -> Value {
    let Ok(tasks) = std::fs::read_dir(proc_dir(pid).join("task")) else {
        return Value::Null;
    };
    let mut groups: BTreeMap<(String, String, String), u32> = BTreeMap::new();
    for task in tasks.flatten() {
        let dir = task.path();
        let read = |name: &str| {
            std::fs::read_to_string(dir.join(name))
                .map(|text| text.trim().to_string())
                .unwrap_or_default()
        };
        let state = state_in(&read("stat")).unwrap_or('?').to_string();
        *groups
            .entry((read("comm"), state, read("wchan")))
            .or_default() += 1;
    }
    let mut out: Vec<Value> = groups
        .into_iter()
        .map(|((comm, state, wchan), n)| json!({"comm": comm, "state": state, "wchan": wchan, "n": n}))
        .collect();
    out.sort_by_key(|group| std::cmp::Reverse(group["n"].as_u64().unwrap_or(0)));
    Value::Array(out)
}
