//! What a boot console saw, for the boot journal
//! ([`crate::app_log::journal`]) and the app's log: who a machine came up
//! or went for, and why; each stage's start, time and outcome; what each
//! stage waited on and for how long; the machine's facts; how far each
//! stage got; and the end of its output. `docs/boot-logs.md` describes
//! the records.
//!
//! # Invariants
//!
//! - A boot writes a `begin` record, then an `end` one that stands alone:
//!   it repeats who booted. One dropped before it ended (the app quit,
//!   its task stopped) still writes its end, `abandoned`.
//! - A record stays small: waits past [`MAX_WAITS`] are counted, not
//!   kept, and of the output only the last [`TAIL_LINES`] lines are.

use std::collections::{BTreeMap, VecDeque};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::OnceLock;
use std::time::{Duration, Instant, SystemTime};

use aura_core_types::AgentId;
use aura_engine_cloud::{BootEvent, BootStage, StageState};
use serde::Serialize;

use crate::app_log::journal;

/// The records' format, which readers check.
pub(super) const SCHEMA: &str = "aura.boot/v1";

/// Most waits a record keeps.
pub(super) const MAX_WAITS: usize = 200;

/// Lines of output a record keeps: the last.
pub(super) const TAIL_LINES: usize = 20;

/// What the end record of a boot dropped before it ended says.
const ABANDONED: &str = "the boot was dropped before it ended: the app quit or its task stopped";

/// A stage under way.
const RUNNING: &str = "running";
/// A stage that finished.
const DONE: &str = "done";
/// A stage that was not needed.
const SKIPPED: &str = "skipped";
/// A stage that failed.
const FAILED: &str = "failed";

/// Boots begun and not yet ended, in this app.
static IN_FLIGHT: AtomicUsize = AtomicUsize::new(0);

/// What a boot console shows: why a machine comes up, or goes.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(in crate::event_loop::cloud) enum BootKind {
    /// A channel member starting on a machine of its own
    Start,
    /// The user connecting or moving the repository merge queue
    MergeRunner,
    /// The user moving an agent to the cloud
    Move,
    /// An agent brought back to this computer
    Recall,
    /// A sleeping machine woken, for a turn or at the user's word
    Wake,
    /// A turn picked up again on a machine that is up
    Reconnect,
    /// A node brought up to this app's build before a turn
    Update,
    /// A member's machine destroyed and a fresh one started
    Replace,
    /// An agent moved back without its copy, its machine destroyed
    MoveAnyway,
    /// A machine destroyed at the user's word
    Destroy,
    /// The user's cloud hub made or finished, after a coordinator's
    /// switch moved it to the cloud
    CloudHub,
}

impl BootKind {
    /// Stable key, as records and log lines name it.
    pub(in crate::event_loop::cloud) const fn key(self) -> &'static str {
        match self {
            Self::Start => "start",
            Self::MergeRunner => "merge_runner",
            Self::Move => "move",
            Self::Recall => "recall",
            Self::Wake => "wake",
            Self::Reconnect => "reconnect",
            Self::Update => "update",
            Self::Replace => "replace",
            Self::MoveAnyway => "move_anyway",
            Self::Destroy => "destroy",
            Self::CloudHub => "cloud_hub",
        }
    }

    /// What its console says it does.
    pub(in crate::event_loop::cloud) const fn title(self) -> &'static str {
        match self {
            Self::Start => "Starting in the cloud",
            Self::MergeRunner => "Connecting cloud merge runner",
            Self::Move => "Moving to the cloud",
            Self::Recall => "Bringing the agent back",
            Self::Wake => "Waking cloud machine",
            Self::Reconnect => crate::cloud::hub::RECONNECTING,
            Self::Update => "Updating its cloud node",
            Self::Replace => "Replacing the cloud machine",
            Self::MoveAnyway => "Moving the agent back anyway",
            Self::Destroy => "Destroying the cloud machine",
            Self::CloudHub => "Cloud hub",
        }
    }
}

/// Who a boot is for, as its records name them.
#[derive(Debug, Clone, Serialize)]
pub(super) struct Who {
    pub(super) agent: AgentNames,
    pub(super) project: Option<ProjectNames>,
    /// Its channel, for a channel's agent
    pub(super) channel: Option<ChannelNames>,
}

impl Who {
    /// `agent`, nothing more known of it.
    pub(super) fn agent(agent: AgentId) -> Self {
        Self {
            agent: AgentNames {
                id: agent.to_hex(),
                name: None,
                code: None,
            },
            project: None,
            channel: None,
        }
    }
}

/// An agent: its id in full, what the UI calls it and its code.
#[derive(Debug, Clone, Serialize)]
pub(super) struct AgentNames {
    pub(super) id: String,
    pub(super) name: Option<String>,
    pub(super) code: Option<String>,
}

/// A project: its id and its folder's name.
#[derive(Debug, Clone, Serialize)]
pub(super) struct ProjectNames {
    pub(super) id: String,
    pub(super) name: String,
}

/// A channel: its id, slug and title.
#[derive(Debug, Clone, Serialize)]
pub(super) struct ChannelNames {
    pub(super) id: String,
    pub(super) slug: String,
    pub(super) title: String,
}

/// Which app wrote a record: its version, the commit it was built from
/// when the build said, when its executable was written, its process,
/// and when it began.
#[derive(Debug, Serialize)]
struct App {
    version: &'static str,
    git: Option<&'static str>,
    built_at: Option<String>,
    pid: u32,
    launched_at: &'static str,
}

/// This app, as its records name it.
fn app() -> &'static App {
    static APP: OnceLock<App> = OnceLock::new();
    APP.get_or_init(|| App {
        version: env!("CARGO_PKG_VERSION"),
        git: crate::git_sha(),
        built_at: std::env::current_exe()
            .and_then(std::fs::metadata)
            .and_then(|meta| meta.modified())
            .ok()
            .map(rfc3339),
        pid: std::process::id(),
        launched_at: journal::launched_at(),
    })
}

/// `time` in UTC, to the millisecond.
fn rfc3339(time: SystemTime) -> String {
    chrono::DateTime::<chrono::Utc>::from(time).to_rfc3339_opts(chrono::SecondsFormat::Millis, true)
}

/// `duration` in whole milliseconds.
fn ms_of(duration: Duration) -> u64 {
    u64::try_from(duration.as_millis()).unwrap_or(u64::MAX)
}

/// A stage as it ran.
#[derive(Debug, Serialize)]
struct StageRun {
    stage: &'static str,
    /// When it began: ms from the boot's begin
    at_ms: u64,
    /// [`RUNNING`], [`DONE`], [`SKIPPED`] or [`FAILED`]
    state: &'static str,
    /// How long it took; for one still running as the boot ended, until
    /// then
    ms: Option<u64>,
    /// Why it was skipped, or failed
    detail: Option<String>,
}

impl StageRun {
    /// The run as the log's line of stages has it: `claim 4100ms`.
    fn line(&self) -> String {
        match (self.state, self.ms) {
            (SKIPPED, _) => format!("{} skipped", self.stage),
            (FAILED, Some(ms)) => format!("{} failed after {ms}ms", self.stage),
            (RUNNING, Some(ms)) => format!("{} unfinished after {ms}ms", self.stage),
            (_, Some(ms)) => format!("{} {ms}ms", self.stage),
            (state, None) => format!("{} {state}", self.stage),
        }
    }
}

/// A wait of a stage on a slow call.
#[derive(Debug, Serialize)]
struct WaitRun {
    stage: &'static str,
    /// What it waited on, as first said
    what: String,
    /// What it said last, when that changed (its progress)
    #[serde(skip_serializing_if = "Option::is_none")]
    last: Option<String>,
    /// When it began: ms from the boot's begin
    at_ms: u64,
    /// How long it took; for one under way as the boot ended, until then
    ms: Option<u64>,
    /// When it would have given up
    limit_ms: Option<u64>,
}

impl WaitRun {
    /// The wait goes on, now saying `what`, giving up after `limit`.
    fn said(&mut self, what: &str, limit: Option<Duration>) {
        if what != self.what {
            self.last = Some(what.to_string());
        }
        self.limit_ms = limit.map(ms_of);
    }

    /// The wait as the log has it: `snapshot building aura-x: 95000ms`.
    fn line(&self) -> String {
        format!("{} {}: {}ms", self.stage, self.what, self.ms.unwrap_or(0))
    }
}

/// How far a stage got.
#[derive(Debug, Clone, Copy, Serialize)]
struct Progress {
    done: u64,
    total: u64,
}

/// The command output a boot showed.
#[derive(Debug, Default, Serialize)]
struct Output {
    lines: u64,
    stderr_lines: u64,
    /// The last [`TAIL_LINES`], as `[stage] line`, or `[stage stderr]
    /// line` from stderr
    tail: VecDeque<String>,
}

impl Output {
    /// Note `line`, of `stage`, from stderr when `stderr`.
    fn note(&mut self, stage: BootStage, stderr: bool, line: &str) {
        self.lines += 1;
        self.stderr_lines += u64::from(stderr);
        if self.tail.len() == TAIL_LINES {
            self.tail.pop_front();
        }
        let from = if stderr { " stderr" } else { "" };
        self.tail
            .push_back(format!("[{}{from}] {line}", stage.key()));
    }
}

/// When a boot began, and how many were under way then, itself included.
struct Began {
    at: Instant,
    at_wall: String,
    in_flight: usize,
}

/// What a boot console saw, from its begin to its end.
pub(super) struct BootRecord {
    /// The console's id, which its log lines carry
    boot: String,
    kind: BootKind,
    /// What started it, when known
    cause: Option<String>,
    who: Who,
    /// The span its boot runs in, where its record is logged
    span: tracing::Span,
    began: Option<Began>,
    /// How long its work ran before its console began: the engine can
    /// start a stage first (a turn's reconnect). Every `at_ms` and its
    /// `ms` count from that start.
    lead_ms: u64,
    ended: bool,
    /// Most boots under way at once while it ran, itself included
    most_in_flight: usize,
    /// The stages it planned, in order
    plan: Vec<&'static str>,
    stages: Vec<StageRun>,
    waits: Vec<WaitRun>,
    /// Waits past [`MAX_WAITS`]
    waits_dropped: u64,
    /// The stages whose wait under way is one of those
    dropping: Vec<&'static str>,
    facts: BTreeMap<String, String>,
    progress: BTreeMap<&'static str, Progress>,
    output: Output,
}

mod end;
mod note;
