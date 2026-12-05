//! The supervisor on Unix: it starts the app as its child, watches it
//! (its exit, its beat, the stop signals) and starts it again after a
//! crash or a freeze.

mod child;
mod relay;
mod signals;
mod watching;

#[cfg(test)]
mod tests;

pub(crate) use child::ChildSpec;
pub(crate) use signals::Watch;

use super::crashes::Crashes;
use super::end::{end_of, how_it_ended, passed, End, Ending};
use super::Limits;
use aura_app::app_log::supervision::{self, AppBeat};
use serde_json::{json, Value};
use std::path::PathBuf;
use std::process::{Child, ExitCode};
use std::time::{Duration, Instant};

pub(super) fn parent() -> Option<ExitCode> {
    let program = exe()?;
    let runtime = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .ok()?;
    let home = aura_config::AuraHome::resolve().ok().map(|home| home.path);
    let spec = ChildSpec {
        program,
        args: std::env::args_os().skip(1).collect(),
        env: Vec::new(),
    };
    let supervisor = Supervisor::new(spec, home, Limits::default());
    #[cfg(target_os = "linux")]
    if let Some(home) = &supervisor.home {
        super::takeover::settle(home, &super::takeover::Pace::default());
    }
    runtime.block_on(async {
        let mut watch = Watch::new();
        let child = supervisor.start().ok()?;
        Some(supervisor.run(child, &mut watch).await)
    })
}

/// This binary: Linux names one replaced since it started
/// `<path> (deleted)`, and the path holds the new build.
fn exe() -> Option<PathBuf> {
    let exe = std::env::current_exe().ok()?;
    let replaced = exe
        .to_str()
        .and_then(|path| path.strip_suffix(" (deleted)"))
        .map(PathBuf::from);
    Some(replaced.unwrap_or(exe))
}

/// A supervisor: what it runs, where it keeps its records and run
/// folder, and its limits.
pub(crate) struct Supervisor {
    pub(crate) child: ChildSpec,
    /// The resolved `AURA_HOME`, for its journals; none, none written
    pub(crate) home: Option<PathBuf>,
    /// Its run folder, `AURA_HOME/run/supervisor-<pid>`
    pub(crate) run_dir: Option<PathBuf>,
    pub(crate) limits: Limits,
    /// When it started, in Unix milliseconds
    pub(crate) started_ms: u64,
}

impl Supervisor {
    pub(crate) fn new(child: ChildSpec, home: Option<PathBuf>, limits: Limits) -> Self {
        let run_dir = home
            .as_deref()
            .map(|home| supervision::run_dir(home, std::process::id()));
        Self {
            child,
            home,
            run_dir,
            limits,
            started_ms: child::now_ms(),
        }
    }

    /// Make the run folder and start the app the first time.
    pub(crate) fn start(&self) -> std::io::Result<Child> {
        if let Some(dir) = &self.run_dir {
            let _ = std::fs::create_dir_all(dir);
        }
        self.spawn(None).inspect_err(|_| self.finish())
    }

    /// Start the app, `again` the how manyth time after what ending; a
    /// beat left by the run before goes first.
    fn spawn(&self, again: Option<(u32, &str)>) -> std::io::Result<Child> {
        if let Some(dir) = &self.run_dir {
            let _ = std::fs::remove_file(supervision::beat_path(dir));
        }
        let told = child::Told {
            started_ms: self.started_ms,
            run_dir: self.run_dir.as_deref(),
            again,
        };
        child::spawn(&self.child, &told)
    }

    /// Watch `child` and those started after it until one ends for good;
    /// the exit code to end with, as the last one ended.
    pub(crate) async fn run(&self, mut child: Child, watch: &mut Watch) -> ExitCode {
        let mut status = watching::StatusFile::new(self);
        let mut crashes = Crashes::default();
        let mut restarts = 0;
        self.journal("supervisor_start", json!({"child_pid": child.id()}));
        let exit = loop {
            let watched = watching::watch(self, &mut child, watch, &mut status, restarts).await;
            let Ok(ending) = watched else {
                break ExitCode::FAILURE;
            };
            let exit = ExitCode::from(passed(ending.code, ending.signal));
            match self.after(&ending, &mut crashes, watch, restarts + 1).await {
                Some(next) => {
                    child = next;
                    restarts += 1;
                }
                None => break exit,
            }
        };
        self.finish();
        exit
    }

    /// What follows `ending`: the app started again (the `restarts`th
    /// time), or none.
    async fn after(
        &self,
        ending: &Ending,
        crashes: &mut Crashes,
        watch: &mut Watch,
        restarts: u32,
    ) -> Option<Child> {
        let why = match end_of(ending, self.limits.settle) {
            End::Quit => {
                self.journal(
                    "supervisor_end",
                    with(ending, json!({"why": "the app quit"})),
                );
                return None;
            }
            End::Failed => "it ended as it started",
            End::Crash => match crashes.pause(Instant::now(), &self.limits) {
                Some(pause) => {
                    let count = crashes.count();
                    return self.again(ending, pause, count, watch, restarts).await;
                }
                None => "it crashed too often",
            },
        };
        self.journal("app_gave_up", with(ending, json!({"why": why})));
        None
    }

    /// Start the app again after `pause`, unless a stop comes first.
    async fn again(
        &self,
        ending: &Ending,
        pause: Duration,
        crashes: usize,
        watch: &mut Watch,
        restarts: u32,
    ) -> Option<Child> {
        let how = how_it_ended(ending);
        let fields = json!({"how": how, "pause_s": pause.as_secs(), "crashes_10m": crashes});
        self.journal("app_restart", with(ending, fields));
        tokio::select! {
            () = tokio::time::sleep(pause) => {}
            _ = watch.stops.next() => {
                self.journal("supervisor_end", json!({"why": "it was asked to stop"}));
                return None;
            }
        }
        match self.spawn(Some((restarts, &how))) {
            Ok(child) => Some(child),
            Err(error) => {
                let why =
                    json!({"why": "it could not be started again", "error": error.to_string()});
                self.journal("app_gave_up", with(ending, why));
                None
            }
        }
    }

    /// The child's beat, when its run folder holds a whole one.
    fn read_beat(&self) -> Option<AppBeat> {
        let dir = self.run_dir.as_ref()?;
        supervision::read_json(&supervision::beat_path(dir))
    }

    /// Write one record to the journals, with this supervisor's pid.
    pub(crate) fn journal(&self, event: &str, mut fields: Value) {
        let Some(home) = &self.home else {
            return;
        };
        if let Value::Object(map) = &mut fields {
            map.insert("supervisor_pid".to_string(), std::process::id().into());
        }
        supervision::record(home, event, fields);
    }

    /// Its run folder goes: nothing is left to watch.
    fn finish(&self) {
        if let Some(dir) = &self.run_dir {
            let _ = std::fs::remove_dir_all(dir);
        }
    }
}

/// `more`, after what is known of how a run ended.
fn with(ending: &Ending, more: Value) -> Value {
    let mut fields = json!({
        "code": ending.code,
        "signal": ending.signal,
        "ran_s": ending.ran.as_secs(),
        "phase": ending.phase,
        "killed": ending.killed.map(super::health::Health::event),
    });
    if let (Some(fields), Value::Object(more)) = (fields.as_object_mut(), more) {
        fields.extend(more);
    }
    fields
}
