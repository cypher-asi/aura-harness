//! What a run's feed says: its [`Stage`]s, and each [`LiveEvent`] of an
//! entry's run, with how an entry's [`StageMark`]s follow from them
//! ([`apply`]).

use super::pulse::Pulse;
use crate::entry::EntryId;
use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};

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
    /// The runner's heartbeat while the run is under way, with how its
    /// check's processes do ([`Pulse`]); replaces the last one
    Pulse(Pulse),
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
    /// passing status, counts and heartbeats.
    #[must_use]
    pub const fn is_kept(&self) -> bool {
        !matches!(
            self.kind,
            LiveKind::Status { .. } | LiveKind::Tests { .. } | LiveKind::Pulse(_)
        )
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
        LiveKind::Line { .. }
        | LiveKind::Status { .. }
        | LiveKind::Tests { .. }
        | LiveKind::Pulse(_) => {}
    }
}
