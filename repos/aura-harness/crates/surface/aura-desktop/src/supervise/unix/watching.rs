//! One run of the app, watched: its exit, heard at once; its beat,
//! checked every [`Limits::check_every`](super::Limits) and acted on
//! ([`health`]); the stop signals, passed on; and the supervisor's own
//! status, written for the app's panel.

use super::signals::{a_child_ended, Watch};
use super::Supervisor;
use crate::supervise::end::Ending;
use crate::supervise::health::{health, Health, Look};
use aura_app::app_log::supervision::{self, AppBeat, SeqClock, SupervisorStatus};
use rustix::process::{kill_process, Pid, Signal};
use serde_json::json;
use std::os::unix::process::ExitStatusExt;
use std::path::PathBuf;
use std::process::{Child, ExitStatus};
use std::time::{Duration, Instant};

/// The supervisor's `supervisor.json`, written every
/// [`Limits::status_every`](super::Limits).
pub(crate) struct StatusFile {
    path: Option<PathBuf>,
    status: SupervisorStatus,
    written: Option<Instant>,
}

impl StatusFile {
    pub(crate) fn new(supervisor: &Supervisor) -> Self {
        Self {
            path: supervisor.run_dir.as_deref().map(supervision::status_path),
            status: SupervisorStatus {
                pid: std::process::id(),
                start_ticks: supervision::start_ticks(None),
                started_ms: supervisor.started_ms,
                ..SupervisorStatus::default()
            },
            written: None,
        }
    }

    /// Write it at `now` if it is due, saying the child and its restarts.
    fn keep(&mut self, now: Instant, every: Duration, child_pid: u32, restarts: u32) {
        let due = self
            .written
            .is_none_or(|at| now.saturating_duration_since(at) >= every);
        let Some(path) = self.path.as_ref().filter(|_| due) else {
            return;
        };
        self.status.seq += 1;
        self.status.child_pid = Some(child_pid);
        self.status.restarts = restarts;
        let _ = supervision::write_json(path, &self.status);
        self.written = Some(now);
    }
}

/// What the supervisor knows of the run it watches.
struct Looking {
    pid: u32,
    started: Instant,
    clock: SeqClock,
    /// The child's last beat
    beat: Option<AppBeat>,
    /// When a stop was passed on to it
    asked: Option<Instant>,
    /// Why and when it was killed
    killed: Option<(Health, Instant)>,
    said_unkillable: bool,
    checked: Option<Instant>,
}

/// Watch `child` until it ends; how it ended.
pub(crate) async fn watch(
    supervisor: &Supervisor,
    child: &mut Child,
    watch: &mut Watch,
    status: &mut StatusFile,
    restarts: u32,
) -> std::io::Result<Ending> {
    let limits = &supervisor.limits;
    let mut looking = Looking::new(child.id());
    loop {
        if let Some(exit) = child.try_wait()? {
            return Ok(looking.ending(exit, supervisor.read_beat()));
        }
        let now = Instant::now();
        status.keep(now, limits.status_every, looking.pid, restarts);
        if looking
            .checked
            .is_none_or(|at| now.saturating_duration_since(at) >= limits.check_every)
        {
            looking.check(supervisor, child, now);
        }
        tokio::select! {
            () = tokio::time::sleep(limits.poll) => {}
            () = a_child_ended(&mut watch.exits) => {}
            sig = watch.stops.next() => {
                looking.asked.get_or_insert(now);
                let _ = kill_process(Pid::from_child(child), sig);
            }
        }
    }
}

impl Looking {
    fn new(pid: u32) -> Self {
        Self {
            pid,
            started: Instant::now(),
            clock: SeqClock::default(),
            beat: None,
            asked: None,
            killed: None,
            said_unkillable: false,
            checked: None,
        }
    }

    /// One check at `now`: the beat read and judged; an app killed and
    /// still there past [`Limits::kill_wait`](super::Limits) recorded.
    fn check(&mut self, supervisor: &Supervisor, child: &Child, now: Instant) {
        self.checked = Some(now);
        let read = supervisor.read_beat();
        let silent = self
            .clock
            .see(read.as_ref().map(|beat| (beat.pid, beat.seq)), now)
            .unwrap_or_default();
        if let Some(beat) = read.as_ref().filter(|beat| beat.pid == self.pid) {
            self.beat = Some(beat.clone());
        }
        match self.killed {
            None => self.judge(supervisor, child, read.as_ref(), silent, now),
            Some((_, at))
                if !self.said_unkillable
                    && now.saturating_duration_since(at) >= supervisor.limits.kill_wait =>
            {
                self.said_unkillable = true;
                let fields = json!({
                    "pid": self.pid,
                    "waited_s": now.saturating_duration_since(at).as_secs(),
                    "state": supervision::proc_state(self.pid).map(String::from),
                    "threads": supervision::threads_of(Some(self.pid)),
                });
                supervisor.journal("app_unkillable", fields);
            }
            Some(_) => {}
        }
    }

    /// Kill the app when its `beat`, silent for `silent`, says it is not
    /// well, with a record of what it waited on first.
    fn judge(
        &mut self,
        supervisor: &Supervisor,
        child: &Child,
        beat: Option<&AppBeat>,
        silent: Duration,
        now: Instant,
    ) {
        let look = Look {
            child_pid: self.pid,
            beat,
            silent,
            asked_for: self.asked.map(|at| now.saturating_duration_since(at)),
        };
        let verdict = health(&look, &supervisor.limits);
        if verdict == Health::Fine {
            return;
        }
        let own = beat.filter(|beat| beat.pid == self.pid);
        let fields = json!({
            "pid": self.pid,
            "phase": own.map(|beat| beat.phase),
            "stuck_s": own.map(|beat| beat.stuck_ms / 1000),
            "phase_s": own.map(|beat| beat.phase_ms / 1000),
            "silent_s": silent.as_secs(),
            "asked": self.asked.is_some(),
            "restart": verdict == Health::RestartOverdue,
            "state": supervision::proc_state(self.pid).map(String::from),
            "threads": supervision::threads_of(Some(self.pid)),
        });
        supervisor.journal(verdict.event(), fields);
        let _ = kill_process(Pid::from_child(child), Signal::KILL);
        self.killed = Some((verdict, now));
    }

    /// How the run ended with `exit`, its `last` beat read after it.
    fn ending(&self, exit: ExitStatus, last: Option<AppBeat>) -> Ending {
        let beat = last
            .filter(|beat| beat.pid == self.pid)
            .or_else(|| self.beat.clone());
        Ending {
            code: exit.code(),
            signal: exit.signal(),
            asked: self.asked.is_some(),
            ran: self.started.elapsed(),
            phase: beat.map(|beat| beat.phase),
            killed: self.killed.map(|(why, _)| why),
        }
    }
}
