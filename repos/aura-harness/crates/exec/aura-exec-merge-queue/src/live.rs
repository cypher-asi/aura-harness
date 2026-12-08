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
//! - A run under way here beats ([`pulse`]) from its begin to its end,
//!   with how its check's processes do while one runs
//!   ([`Feed::watch`]).

use crate::entry::{EntryId, MergeEntry};
use chrono::Utc;
use std::collections::{HashMap, VecDeque};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use tokio::sync::broadcast;
use tokio_util::sync::CancellationToken;

mod event;
mod log_tail;
mod pulse;
mod run_log;
mod waiting;
pub use event::{apply, LiveEvent, LiveKind, Stage, StageMark, Tone};
pub(crate) use log_tail::LogTail;
pub(crate) use pulse::CheckWatch;
pub use pulse::{CheckPulse, Pulse, RunningTest, PULSE_EVERY};
pub use run_log::{LogChunk, LogQuery, RunLogs, READ_MAX};
pub use waiting::WaitingOn;

/// Step and line events a new listener gets first.
pub const BACKLOG: usize = 300;
/// Events a listener may fall behind by before it skips ahead.
const CHANNEL: usize = 1024;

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
    /// Stops the heartbeat of the run under way here
    beat: Option<CancellationToken>,
    /// The check the run under way here runs now
    watched: Option<CheckWatch>,
    /// What the run under way here waits on now ([`waiting`])
    waiting: Option<WaitingOn>,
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
            state.watched = None;
            state.waiting = None;
            self.start_beat(&mut state);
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
        {
            let mut state = self.state();
            state.waiting = None;
            if let Some(phase) = &mut state.phase {
                *phase = (Some(stage), tokio::time::Instant::now());
            }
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
        state.watched = None;
        state.waiting = None;
        if let Some(beat) = state.beat.take() {
            beat.cancel();
        }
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
