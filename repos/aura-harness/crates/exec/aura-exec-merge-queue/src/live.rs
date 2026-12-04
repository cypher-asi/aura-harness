//! A run's live feed: the steps an entry goes through as they happen,
//! and the lines its checks print, for the QUEUE tab to stream
//! (`docs/merge-queue-runner.md`, "Live feed and progress").
//!
//! The integrator that lands an entry reports into its queue's [`Feed`]:
//! the run starts ([`Feed::begin`]), enters each [`Stage`] in turn
//! ([`Feed::stage`]), says what it does ([`Feed::line`], [`Feed::status`],
//! [`Feed::tests`]) and ends ([`Feed::end`]). Each report is a
//! [`LiveEvent`] per entry of the run, broadcast to every listener; a
//! hub mirroring a cloud runner puts the runner's events into its own
//! feed with [`Feed::send`].
//!
//! ## Invariants
//!
//! - An entry's [`StageMark`]s are a function of its events alone
//!   ([`apply`]): a stage's start ends the one before it as passed, and the
//!   run's end ends the last as the run went. A new run (a merge step
//!   again, after the target moved) starts the marks over.
//! - The feed is memory only, bounded: the last [`BACKLOG`] step and
//!   line events, and each entry's latest status and test count, which a
//!   new listener gets first ([`Feed::subscribe`]). What lasts is each
//!   finished entry's marks, which its processor saves on it
//!   ([`MergeEntry::stages`]).
//! - Sending never blocks or fails: no listener is fine, and a slow one
//!   skips ahead.
//! - The feed knows the step its own run is in and since when
//!   ([`Feed::phase`]), so the processor can cut off a run stuck in one
//!   (`processor/lease.rs`). Events another queue sends in don't count.

use crate::entry::{EntryId, MergeEntry};
use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};
use std::collections::{HashMap, VecDeque};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use tokio::sync::broadcast;

mod log_tail;
mod run_log;
pub(crate) use log_tail::LogTail;
pub use run_log::{LogChunk, LogQuery, RunLogs, READ_MAX};

/// Step and line events a new listener gets first.
pub const BACKLOG: usize = 300;
/// Events a listener may fall behind by before it skips ahead.
const CHANNEL: usize = 1024;

/// A step of a run, in the order a run takes them.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Stage {
    /// Fetching the branch and merging it with the target
    Merge,
    /// The build check
    Build,
    /// The test check
    Test,
    /// Pushing the tested merge to the target (through its PR)
    Land,
}

impl Stage {
    /// Every stage, in order.
    pub const ALL: [Self; 4] = [Self::Merge, Self::Build, Self::Test, Self::Land];

    /// Lower-case name, as the QUEUE tab shows it.
    #[must_use]
    pub const fn label(self) -> &'static str {
        match self {
            Self::Merge => "merge",
            Self::Build => "build",
            Self::Test => "test",
            Self::Land => "land",
        }
    }
}

/// When a stage of an entry's run started and ended, and how.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct StageMark {
    /// The stage
    pub stage: Stage,
    /// When it started
    pub started_at: DateTime<Utc>,
    /// When it ended; `None` while it runs
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub ended_at: Option<DateTime<Utc>>,
    /// Whether it passed, once it ended
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub passed: Option<bool>,
}

impl StageMark {
    /// How long it took, once it ended.
    #[must_use]
    pub fn took(&self) -> Option<chrono::Duration> {
        self.ended_at.map(|end| end - self.started_at)
    }
}

/// How a feed line reads.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Tone {
    /// What happens
    #[default]
    Plain,
    /// Something passed
    Good,
    /// Something failed
    Bad,
}

/// What happened in a run.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum LiveKind {
    /// `stage` started, saying what it does; the stage before it passed
    Stage {
        /// The stage
        stage: Stage,
        /// What it does, in a line
        said: String,
    },
    /// A line of the feed, kept
    Line {
        /// The line
        text: String,
        /// How it reads
        #[serde(default)]
        tone: Tone,
    },
    /// What happens right now, replacing the last status
    Status {
        /// The status
        text: String,
    },
    /// Tests run so far, of all the test check runs
    Tests {
        /// Run, passed or not
        done: u32,
        /// In all
        total: u32,
    },
    /// The run ended
    Ended {
        /// Whether it landed
        passed: bool,
    },
}

/// One thing that happened to an entry's run, as the feed sends it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct LiveEvent {
    /// The entry, by its id in the queue that sends it
    pub id: EntryId,
    /// Its branch
    pub branch: String,
    /// Its head: with the branch, the entry in any queue of the repo
    pub head: String,
    /// When
    pub at: DateTime<Utc>,
    /// What
    pub kind: LiveKind,
}

impl LiveEvent {
    /// Whether a listener keeps it as history: steps and lines, not the
    /// passing status and counts.
    #[must_use]
    pub const fn is_kept(&self) -> bool {
        !matches!(self.kind, LiveKind::Status { .. } | LiveKind::Tests { .. })
    }
}

/// `marks` with `event` applied.
pub fn apply(marks: &mut Vec<StageMark>, event: &LiveEvent) {
    let close = |marks: &mut Vec<StageMark>, passed: bool| {
        if let Some(open) = marks.iter_mut().rev().find(|m| m.ended_at.is_none()) {
            open.ended_at = Some(event.at);
            open.passed = Some(passed);
        }
    };
    match &event.kind {
        LiveKind::Stage { stage, .. } => {
            if *stage == Stage::Merge {
                marks.clear();
            }
            close(marks, true);
            marks.push(StageMark {
                stage: *stage,
                started_at: event.at,
                ended_at: None,
                passed: None,
            });
        }
        LiveKind::Ended { passed } => close(marks, *passed),
        LiveKind::Line { .. } | LiveKind::Status { .. } | LiveKind::Tests { .. } => {}
    }
}

/// A queue's live feed. Clones share it.
#[derive(Clone)]
pub struct Feed {
    inner: Arc<Inner>,
}

struct Inner {
    tx: broadcast::Sender<LiveEvent>,
    state: Mutex<FeedState>,
    /// Where its own runs' whole output goes, when kept
    logs: Option<RunLogs>,
}

#[derive(Default)]
struct FeedState {
    backlog: VecDeque<LiveEvent>,
    /// Each entry's latest status and test count
    latest: HashMap<EntryId, Vec<LiveEvent>>,
    marks: HashMap<EntryId, Vec<StageMark>>,
    /// The entries of the run under way here: id, branch, head
    running: Vec<(EntryId, String, String)>,
    /// The same entries with their attempts: the run logs written to
    logged: Vec<(EntryId, u32)>,
    /// The step the run under way here is in (`None`: not in one yet),
    /// and since when
    phase: Option<(Option<Stage>, tokio::time::Instant)>,
}

impl Default for Feed {
    fn default() -> Self {
        Self::new()
    }
}

impl std::fmt::Debug for Feed {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Feed").finish_non_exhaustive()
    }
}

impl Feed {
    /// A feed no one listens to yet.
    #[must_use]
    pub fn new() -> Self {
        Self::with_logs(None)
    }

    /// A feed that keeps each of its runs' whole output in `logs`.
    #[must_use]
    pub fn recording(logs: RunLogs) -> Self {
        Self::with_logs(Some(logs))
    }

    fn with_logs(logs: Option<RunLogs>) -> Self {
        let (tx, _) = broadcast::channel(CHANNEL);
        Self {
            inner: Arc::new(Inner {
                tx,
                state: Mutex::new(FeedState::default()),
                logs,
            }),
        }
    }

    /// Where its runs' whole output is kept, when it is.
    #[must_use]
    pub fn logs(&self) -> Option<&RunLogs> {
        self.inner.logs.as_ref()
    }

    /// Add `bytes` to the logs of the run under way.
    pub fn output(&self, bytes: &[u8]) {
        let Some(logs) = &self.inner.logs else {
            return;
        };
        let logged = self.state().logged.clone();
        logs.append(&logged, bytes);
    }

    fn state(&self) -> MutexGuard<'_, FeedState> {
        self.inner
            .state
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
    }

    /// Send `event`: keep it, mark its stages, and tell every listener.
    pub fn send(&self, event: LiveEvent) {
        let mut state = self.state();
        apply(state.marks.entry(event.id.clone()).or_default(), &event);
        if event.is_kept() {
            if state.backlog.len() >= BACKLOG {
                state.backlog.pop_front();
            }
            state.backlog.push_back(event.clone());
        } else {
            let latest = state.latest.entry(event.id.clone()).or_default();
            latest.retain(|kept| {
                std::mem::discriminant(&kept.kind) != std::mem::discriminant(&event.kind)
            });
            latest.push(event.clone());
        }
        // Sent under the lock, so a listener subscribing now gets it once:
        // in the backlog it read, or on its receiver. No listener is fine.
        let _ = self.inner.tx.send(event);
    }

    /// What was sent so far (the backlog, then each entry's latest status
    /// and count) and everything sent from now on.
    #[must_use]
    pub fn subscribe(&self) -> (Vec<LiveEvent>, broadcast::Receiver<LiveEvent>) {
        let state = self.state();
        let mut sent: Vec<LiveEvent> = state.backlog.iter().cloned().collect();
        sent.extend(state.latest.values().flatten().cloned());
        (sent, self.inner.tx.subscribe())
    }

    /// Entry `id`'s stages so far.
    #[must_use]
    pub fn marks(&self, id: &EntryId) -> Vec<StageMark> {
        self.state().marks.get(id).cloned().unwrap_or_default()
    }

    /// Entry `id`'s stages, forgetting them and its latest status: its run
    /// is over.
    pub fn take_marks(&self, id: &EntryId) -> Vec<StageMark> {
        let mut state = self.state();
        state.latest.remove(id);
        state.marks.remove(id).unwrap_or_default()
    }

    /// A run of `entries` starts here: what follows is about them.
    pub fn begin(&self, entries: &[MergeEntry]) {
        let logged: Vec<(EntryId, u32)> = entries
            .iter()
            .map(|entry| (entry.id.clone(), entry.attempts.max(1)))
            .collect();
        {
            let mut state = self.state();
            state.running = entries
                .iter()
                .map(|entry| (entry.id.clone(), entry.branch.clone(), entry.head.clone()))
                .collect();
            state.logged.clone_from(&logged);
            state.phase = Some((None, tokio::time::Instant::now()));
        }
        if let Some(logs) = &self.inner.logs {
            logs.begin(&logged, &run_header(entries));
        }
    }

    /// The step the run under way here is in (`None` before its first)
    /// and how long it has been in it; `None` while no run is.
    #[must_use]
    pub fn phase(&self) -> Option<(Option<Stage>, std::time::Duration)> {
        self.state()
            .phase
            .map(|(stage, since)| (stage, since.elapsed()))
    }

    /// The run under way enters `stage`, doing what `said` says.
    pub fn stage(&self, stage: Stage, said: impl Into<String>) {
        if let Some(phase) = &mut self.state().phase {
            *phase = (Some(stage), tokio::time::Instant::now());
        }
        let said = said.into();
        let at = Utc::now().format("%H:%M:%S");
        self.output(format!("\n▸ {} · {said} · {at}\n", stage.label()).as_bytes());
        self.each(|| LiveKind::Stage {
            stage,
            said: said.clone(),
        });
    }

    /// A line for the run's feed, kept in its log too: the integrator's
    /// own words, not the check's output.
    pub fn say(&self, text: impl Into<String>, tone: Tone) {
        let text = text.into();
        self.output(format!("{text}\n").as_bytes());
        self.line(text, tone);
    }

    /// A line for the run's feed.
    pub fn line(&self, text: impl Into<String>, tone: Tone) {
        let text = text.into();
        self.each(|| LiveKind::Line {
            text: text.clone(),
            tone,
        });
    }

    /// What the run does right now.
    pub fn status(&self, text: impl Into<String>) {
        let text = text.into();
        self.each(|| LiveKind::Status { text: text.clone() });
    }

    /// Tests run so far of `total`.
    pub fn tests(&self, done: u32, total: u32) {
        self.each(|| LiveKind::Tests { done, total });
    }

    /// The run under way ended, landing its entries or not.
    pub fn end(&self, passed: bool) {
        let how = if passed { "landed" } else { "did not land" };
        let at = Utc::now().format("%H:%M:%S");
        self.output(format!("\n▸ {how} · {at}\n").as_bytes());
        self.each(|| LiveKind::Ended { passed });
        let mut state = self.state();
        state.running.clear();
        state.logged.clear();
        state.phase = None;
    }

    /// Send `kind` for each entry of the run under way.
    fn each(&self, kind: impl Fn() -> LiveKind) {
        let running = self.state().running.clone();
        let at = Utc::now();
        for (id, branch, head) in running {
            self.send(LiveEvent {
                id,
                branch,
                head,
                at,
                kind: kind(),
            });
        }
    }
}

/// The line a run's log starts with, for each of its entries.
fn run_header(entries: &[MergeEntry]) -> String {
    let at = Utc::now().format("%Y-%m-%d %H:%M:%S UTC");
    let mut header = String::new();
    for entry in entries {
        let head: String = entry.head.chars().take(8).collect();
        let attempt = entry.attempts.max(1);
        header.push_str(&format!(
            "── {} · {} @ {head} · attempt {attempt} · {at}\n",
            entry.id.as_str(),
            entry.branch
        ));
    }
    header
}

/// Events a [`forward`]ed receiver holds before the feed waits on it.
const FORWARD: usize = 256;

/// `feed`'s events on a channel of their own, what was sent so far
/// first: for a reader in another task, such as a socket's writer. The
/// forwarding ends when the receiver is dropped; a reader too slow skips
/// what it missed.
#[must_use]
pub fn forward(feed: &Feed) -> tokio::sync::mpsc::Receiver<LiveEvent> {
    let (tx, rx) = tokio::sync::mpsc::channel(FORWARD);
    let (sent, mut events) = feed.subscribe();
    tokio::spawn(async move {
        for event in sent {
            if tx.send(event).await.is_err() {
                return;
            }
        }
        loop {
            let next = tokio::select! {
                () = tx.closed() => return,
                next = events.recv() => next,
            };
            let event = match next {
                Ok(event) => event,
                Err(broadcast::error::RecvError::Lagged(_)) => continue,
                Err(broadcast::error::RecvError::Closed) => return,
            };
            if tx.send(event).await.is_err() {
                return;
            }
        }
    });
    rx
}

impl crate::state::QueueState {
    /// Keep `stages` on entry `id` while it runs, for its history and the
    /// estimates of later runs ([`crate::estimate`]).
    pub fn set_stages(&mut self, id: &EntryId, stages: Vec<StageMark>) {
        let running = self
            .entries
            .iter_mut()
            .find(|entry| &entry.id == id && entry.status == crate::MergeStatus::Running);
        if let Some(entry) = running {
            entry.stages = stages;
        }
    }
}

#[cfg(test)]
pub(crate) mod tests;
