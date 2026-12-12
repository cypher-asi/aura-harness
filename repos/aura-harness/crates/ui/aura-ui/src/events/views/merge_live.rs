//! A waiting or running merge as QUEUE follows it live: its steps with
//! their usual times, its feed, and how far along it is
//! ([`MergeLiveView::progress_at`]). Times are Unix seconds, so the
//! progress is plain arithmetic at any moment the tab draws.

use serde::{Deserialize, Serialize};

mod state;
pub use state::{
    CheckView, Death, PulseView, Quiet, RunState, RunningTestView, WaitingView, IDLE_AFTER,
    IDLE_STUCK_AFTER, QUIET_AFTER, STUCK_AFTER,
};

/// Most feed lines a merge keeps; older ones drop off the top.
pub const FEED_LINES: usize = 200;

/// Of the usual time, the most a step still running counts as done: a
/// bar never reads full before the step ends.
const OPEN_CAP: f64 = 0.95;

/// How a feed line reads.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum FeedTone {
    /// What happens
    #[default]
    Plain,
    /// Something passed
    Good,
    /// Something failed
    Bad,
}

/// One line of a merge's feed.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct FeedLineView {
    /// When, Unix seconds
    pub at: i64,
    /// The line
    pub text: String,
    /// How it reads
    #[serde(default)]
    pub tone: FeedTone,
    /// The step it came in (`build`); the one under way when it is
    /// taken in without one
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub stage: Option<String>,
}

/// One step of a merge's run: `merge`, `build`, `test` or `land`.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct StageView {
    /// Its name
    pub stage: String,
    /// What it does, when it said
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub said: Option<String>,
    /// When it started, Unix seconds; `None` until it does
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub started: Option<i64>,
    /// When it ended, Unix seconds
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub ended: Option<i64>,
    /// Whether it passed, once it ended
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub passed: Option<bool>,
    /// How long it usually takes, seconds, when recent runs say
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub usual: Option<i64>,
}

/// A waiting or running merge, live.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct MergeLiveView {
    /// The entry's id (`q17`)
    pub id: String,
    /// Whether it is under test now
    pub running: bool,
    /// When its run started, Unix seconds
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub started: Option<i64>,
    /// Its steps, in order, each with its usual time
    #[serde(default)]
    pub stages: Vec<StageView>,
    /// Tests run so far, of all, while its test step counts them
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub tests: Option<(u32, u32)>,
    /// What it does right now
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub status: Option<String>,
    /// Its feed, oldest first, at most [`FEED_LINES`]
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub lines: Vec<FeedLineView>,
    /// A free waiting entry's place in line, 1 the next to run
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub place: Option<usize>,
    /// When a waiting entry should start, Unix seconds
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub starts: Option<i64>,
    /// When its run last said anything (a step, a line, its status or
    /// test count, not a heartbeat), Unix seconds
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub heard: Option<i64>,
    /// The runner's latest heartbeat for its run
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub pulse: Option<PulseView>,
}

/// What a running merge just did, sent between whole queues.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum LiveUpdate {
    /// A line for its feed
    Line(FeedLineView),
    /// What it does right now
    Status(String),
    /// Tests run so far, of all
    Tests(u32, u32),
    /// The runner's heartbeat, which says how its check does but not
    /// that the run said anything
    Pulse(PulseView),
}

/// How far along a run is at a moment.
#[derive(Debug, Clone, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct Progress {
    /// Done, from 0 to 1
    pub done: f64,
    /// Seconds since it started
    pub elapsed: i64,
    /// Seconds it should still take; `None` without an estimate, or once
    /// its step ran past its usual time
    pub left: Option<i64>,
    /// Its step running now
    pub stage: Option<String>,
    /// Its step ran past its usual time
    pub over: bool,
}

impl MergeLiveView {
    /// Add `line`, dropping the oldest past [`FEED_LINES`].
    pub fn push_line(&mut self, line: FeedLineView) {
        if self.lines.len() >= FEED_LINES {
            self.lines.remove(0);
        }
        self.lines.push(line);
    }

    /// Take in `update`, heard at `now` (Unix seconds).
    pub fn apply_at(&mut self, update: LiveUpdate, now: i64) {
        if !matches!(update, LiveUpdate::Pulse(_)) {
            self.heard = Some(self.heard.map_or(now, |heard| heard.max(now)));
        }
        self.apply(update);
    }

    /// What a running merge is doing at `now` ([`RunState::of`]); `None`
    /// for one waiting, or with no start to count from.
    #[must_use]
    pub fn state_at(&self, now: i64) -> Option<RunState> {
        if !self.running {
            return None;
        }
        let since = self.heard.or(self.started)?;
        Some(RunState::of((now - since).max(0), self.pulse.as_ref(), now))
    }

    /// How long a running merge has said nothing at `now` and what it is
    /// doing, once that is past [`QUIET_AFTER`] or its runner or check is
    /// gone; counted from its start when it said nothing yet. `None` for
    /// one waiting or speaking up. Silence that no heartbeat explains
    /// isn't stuck while its step is [`Self::on_time_at`]: it only says
    /// nothing was heard, and a long build or test says little.
    #[must_use]
    pub fn quiet_at(&self, now: i64) -> Option<Quiet> {
        let state = self.state_at(now)?;
        let since = self.heard.or(self.started)?;
        let secs = (now - since).max(0);
        if secs < QUIET_AFTER && !matches!(state, RunState::Dead(_)) {
            return None;
        }
        let mut quiet = Quiet::new(secs, state);
        if state == RunState::Quiet && self.on_time_at(now) {
            quiet.stuck = false;
        }
        Some(quiet)
    }

    /// Whether the step under way at `now` has run no longer than half
    /// again its usual time; `false` when either is unknown.
    #[must_use]
    pub fn on_time_at(&self, now: i64) -> bool {
        self.open_stage()
            .and_then(|stage| Some(((now - stage.started?).max(0), stage.usual?)))
            .is_some_and(|(ran, usual)| ran * 2 <= usual * 3)
    }

    /// Take in `update`.
    pub fn apply(&mut self, update: LiveUpdate) {
        match update {
            LiveUpdate::Line(mut line) => {
                if line.stage.is_none() {
                    line.stage = self.open_stage().map(|stage| stage.stage.clone());
                }
                self.push_line(line);
            }
            LiveUpdate::Status(status) => self.status = Some(status),
            LiveUpdate::Tests(done, total) => self.tests = Some((done, total)),
            LiveUpdate::Pulse(pulse) => self.pulse = Some(pulse),
        }
    }

    /// The step running now, if any.
    #[must_use]
    pub fn open_stage(&self) -> Option<&StageView> {
        self.stages
            .iter()
            .rev()
            .find(|stage| stage.started.is_some() && stage.ended.is_none())
    }

    /// How far along the run is at `now`, Unix seconds; `None` unless it
    /// runs. Each step weighs its usual time (or, without one for every
    /// step, the same); a step running counts its time so far against its
    /// usual time, never past [`OPEN_CAP`] of it, and the test step its
    /// tests run of all when it counts them.
    #[must_use]
    pub fn progress_at(&self, now: i64) -> Option<Progress> {
        if !self.running {
            return None;
        }
        let started = self
            .started
            .or_else(|| self.stages.iter().find_map(|stage| stage.started))?;
        let weighed = self.stages.iter().all(|stage| stage.usual.is_some());
        let weight = |stage: &StageView| {
            if weighed {
                stage.usual.unwrap_or(1).max(1)
            } else {
                1
            }
        };
        let total: i64 = self.stages.iter().map(weight).sum::<i64>().max(1);
        let mut done = 0.0;
        let (mut left, mut over) = (Some(0), false);
        for stage in &self.stages {
            let part = self.part_done(stage, now);
            done += part * seconds(weight(stage));
            let (stage_left, stage_over) = time_left(stage, now);
            over |= stage_over;
            left = left.zip(stage_left).map(|(a, b)| a + b);
        }
        Some(Progress {
            done: (done / seconds(total)).clamp(0.0, 1.0),
            elapsed: (now - started).max(0),
            left: left.filter(|_| !over),
            stage: self.open_stage().map(|stage| stage.stage.clone()),
            over,
        })
    }

    /// How much of `stage` is done at `now`, from 0 to 1.
    fn part_done(&self, stage: &StageView, now: i64) -> f64 {
        match (stage.started, stage.ended) {
            (_, Some(_)) => 1.0,
            (None, None) => 0.0,
            (Some(started), None) => {
                if let Some((done, total)) = self.tests.filter(|(_, total)| *total > 0) {
                    if stage.stage == "test" {
                        return (f64::from(done) / f64::from(total)).min(OPEN_CAP);
                    }
                }
                match stage.usual {
                    Some(usual) if usual > 0 => {
                        (seconds(now - started) / seconds(usual)).min(OPEN_CAP)
                    }
                    _ => 0.5,
                }
            }
        }
    }
}

/// `n` seconds as a float: any run's length fits an `i32` exactly.
fn seconds(n: i64) -> f64 {
    f64::from(i32::try_from(n.max(0)).unwrap_or(i32::MAX))
}

/// What `stage` still needs at `now`, and whether it ran past its usual
/// time: nothing once ended, its usual time before it starts.
fn time_left(stage: &StageView, now: i64) -> (Option<i64>, bool) {
    match (stage.started, stage.ended, stage.usual) {
        (_, Some(_), _) => (Some(0), false),
        (None, None, usual) => (usual, false),
        (Some(started), None, Some(usual)) => {
            let ran = (now - started).max(0);
            (Some((usual - ran).max(0)), ran > usual)
        }
        (Some(_), None, None) => (None, false),
    }
}

#[cfg(test)]
mod tests;
