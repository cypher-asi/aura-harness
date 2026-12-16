//! A launch taking over from the one before it (Linux). Before a new
//! supervisor starts its app, it looks at the other run folders under
//! `AURA_HOME/run/`: an app still quitting, restarting or exiting after a
//! freeze holds the database lock for a little longer, so the launch
//! waits for it (at most [`Pace::longest`]) instead of starting an app
//! that fails at once on the lock. An app whose supervisor died (an
//! orphan) has nobody to end it, so the launch ends it itself once it is
//! past its deadline or frozen. A run folder with nobody alive in it is
//! removed.
//!
//! # Invariants
//!
//! - A launch never waits longer than [`Pace::longest`].
//! - It kills only an orphan, and only the process its beat names: the
//!   pid and its start time must both match.
//! - A healthy app, or one whose supervisor still runs, is left alone.

use super::Limits;
use aura_app::app_log::supervision::{self, millis, AppBeat, Phase, SeqClock, SupervisorStatus};
use rustix::process::{kill_process, Pid, Signal};
use serde_json::json;
use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

/// How a launch watches the ones before it.
#[derive(Debug, Clone)]
pub(crate) struct Pace {
    /// How often it looks
    pub(crate) tick: Duration,
    /// An orphan running without a new beat this long is ended
    pub(crate) orphan_silence: Duration,
    /// The longest it waits, all told
    pub(crate) longest: Duration,
    pub(crate) limits: Limits,
}

impl Default for Pace {
    fn default() -> Self {
        let limits = Limits::default();
        Self {
            tick: Duration::from_secs(1),
            // Two of the watchdog's ticks, and some.
            orphan_silence: Duration::from_secs(12),
            longest: limits.quit_deadline.max(limits.froze_grace) + limits.kill_wait,
            limits,
        }
    }
}

/// What a launch does with one run folder before it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Verdict {
    /// Nobody in it is alive: it goes
    Remove,
    /// Its app is well, or its supervisor looks after it
    Leave,
    /// Its app is ending, or may be: wait
    Wait,
    /// An orphan past its deadline, or frozen: end it, for this reason
    Kill(&'static str),
}

/// What a launch sees of one run folder.
#[derive(Debug, Clone, Copy)]
pub(crate) struct Predecessor<'a> {
    pub(crate) supervisor_alive: bool,
    pub(crate) app_alive: bool,
    pub(crate) beat: Option<&'a AppBeat>,
    /// How long ago the beat last changed, by this launch's clock
    pub(crate) silent: Duration,
    /// How long this launch has watched it
    pub(crate) watched: Duration,
}

/// What to do with `seen` at `pace`.
pub(crate) fn verdict(seen: &Predecessor<'_>, pace: &Pace) -> Verdict {
    let (true, Some(beat)) = (seen.app_alive, seen.beat) else {
        return if seen.supervisor_alive {
            Verdict::Leave
        } else {
            Verdict::Remove
        };
    };
    let deadline = match beat.phase {
        Phase::Quitting | Phase::Restarting => Some(pace.limits.quit_deadline),
        Phase::Froze => Some(pace.limits.froze_grace),
        Phase::Starting | Phase::Running => None,
    };
    let in_phase = millis(beat.phase_ms) + seen.silent;
    match deadline {
        Some(deadline) if in_phase < deadline || seen.supervisor_alive => Verdict::Wait,
        Some(_) => Verdict::Kill("it hung ending and its supervisor is gone"),
        None if seen.supervisor_alive || beat.phase == Phase::Starting => Verdict::Leave,
        None if millis(beat.stuck_ms) + seen.silent >= pace.limits.freeze => {
            Verdict::Kill("it froze and its supervisor is gone")
        }
        None if seen.watched < pace.orphan_silence => Verdict::Wait,
        None if seen.silent >= pace.orphan_silence => {
            Verdict::Kill("it stopped beating and its supervisor is gone")
        }
        None => Verdict::Leave,
    }
}

/// The run folders in `home` other than this supervisor's.
fn others(home: &Path) -> Vec<PathBuf> {
    let own = supervision::run_dir(home, std::process::id());
    let Ok(entries) = std::fs::read_dir(supervision::runs_dir(home)) else {
        return Vec::new();
    };
    entries
        .flatten()
        .map(|entry| entry.path())
        .filter(|path| *path != own)
        .filter(|path| {
            path.file_name()
                .and_then(|name| name.to_str())
                .is_some_and(|name| name.starts_with("supervisor-"))
        })
        .collect()
}

/// Whether the supervisor of the run folder `dir` still runs: by its
/// status, else by the pid in the folder's name.
fn supervisor_alive(dir: &Path, status: Option<&SupervisorStatus>) -> bool {
    if let Some(status) = status {
        return supervision::is_alive(status.pid, status.start_ticks);
    }
    dir.file_name()
        .and_then(|name| name.to_str())
        .and_then(|name| name.strip_prefix("supervisor-"))
        .and_then(|pid| pid.parse().ok())
        .is_some_and(|pid| supervision::is_alive(pid, None))
}

/// Settle the launches before this one in `home`: wait for those ending,
/// end orphans past their time, remove what is left of dead ones.
pub(crate) fn settle(home: &Path, pace: &Pace) {
    let mut settling = Settling {
        home,
        pace,
        started: Instant::now(),
        clocks: HashMap::new(),
        killed: HashSet::new(),
    };
    loop {
        let now = Instant::now();
        let waiting = others(home)
            .iter()
            .filter(|dir| settling.still_ending(dir, now))
            .count();
        let waited = now.saturating_duration_since(settling.started);
        if waiting == 0 || waited >= pace.longest {
            if waited > Duration::ZERO {
                let fields = json!({"waited_s": waited.as_secs(), "still_ending": waiting});
                supervision::record(home, "relaunch_waited", fields);
            }
            return;
        }
        std::thread::sleep(pace.tick);
    }
}

/// What [`settle`] keeps between its looks.
struct Settling<'a> {
    home: &'a Path,
    pace: &'a Pace,
    started: Instant,
    clocks: HashMap<PathBuf, SeqClock>,
    /// The orphans it killed, each once
    killed: HashSet<u32>,
}

impl Settling<'_> {
    /// Look at run folder `dir` at `now` and act on it; whether its app
    /// is still ending.
    fn still_ending(&mut self, dir: &Path, now: Instant) -> bool {
        let status: Option<SupervisorStatus> =
            supervision::read_json(&supervision::status_path(dir));
        let beat: Option<AppBeat> = supervision::read_json(&supervision::beat_path(dir));
        let key = beat.as_ref().map(|beat| (beat.pid, beat.seq));
        let clock = self.clocks.entry(dir.to_path_buf()).or_default();
        let seen = Predecessor {
            supervisor_alive: supervisor_alive(dir, status.as_ref()),
            app_alive: beat
                .as_ref()
                .is_some_and(|beat| supervision::is_alive(beat.pid, beat.start_ticks)),
            beat: beat.as_ref(),
            silent: clock.see(key, now).unwrap_or_default(),
            watched: now.saturating_duration_since(self.started),
        };
        match verdict(&seen, self.pace) {
            Verdict::Remove => {
                let _ = std::fs::remove_dir_all(dir);
                false
            }
            Verdict::Leave => false,
            Verdict::Wait => true,
            Verdict::Kill(why) => {
                if let Some(beat) = beat.filter(|beat| self.killed.insert(beat.pid)) {
                    take_over(self.home, dir, &beat, why);
                }
                // Waited for too: the lock is let go once it is gone.
                true
            }
        }
    }
}

/// End the orphaned app of run folder `dir`, which its `beat` names.
fn take_over(home: &Path, dir: &Path, beat: &AppBeat, why: &str) {
    // Its pid and start checked once more, just before the signal.
    if !supervision::is_alive(beat.pid, beat.start_ticks) || beat.start_ticks.is_none() {
        return;
    }
    let fields = json!({
        "pid": beat.pid,
        "phase": beat.phase,
        "why": why,
        "run_dir": dir.display().to_string(),
        "state": supervision::proc_state(beat.pid).map(String::from),
        "threads": supervision::threads_of(Some(beat.pid)),
    });
    let pid = i32::try_from(beat.pid).ok().and_then(Pid::from_raw);
    if let Some(pid) = pid {
        let _ = kill_process(pid, Signal::KILL);
        supervision::record(home, "app_taken_over", fields);
    }
}

#[cfg(test)]
mod tests;
