//! Where a running entry is in its run, and how long runs take.
//!
//! A run goes through [`Stage`]s in order: merging with the target,
//! building, running the tests (aura-db's Postgres live tests last, when
//! the entry touches them), landing. The integrator marks the steps it
//! runs itself; a check can name a finer one by printing a
//! [`STAGE_PREFIX`] line (`queue-check: stage: postgres`), which the
//! queue reads from the check's log as it runs. Only known keys count,
//! so a check can never make up a step.
//!
//! Each entry keeps the step it is on ([`StageMark`]) and how long each
//! step of its last run took ([`StageTime`]); [`RunTimes`] turns recent
//! landings into the estimate the QUEUE tab draws its bar and waits with.

use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};

mod times;

pub use times::{RunTimes, StageEstimate, MEASURED_RUNS, RECENT_RUNS};

/// How a check marks the step it starts, on a line of its own.
pub const STAGE_PREFIX: &str = "queue-check: stage:";

/// A step of an entry's run, in the order they come.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Stage {
    /// Fetching the branch and the target and merging them
    Merging,
    /// The build check
    Building,
    /// The test check
    Testing,
    /// aura-db's live tests against a throwaway Postgres, part of the
    /// test check
    Postgres,
    /// Pushing the tested merge to the target, or merging its PR
    Landing,
}

impl Stage {
    /// Every stage, in run order.
    pub const ALL: [Self; 5] = [
        Self::Merging,
        Self::Building,
        Self::Testing,
        Self::Postgres,
        Self::Landing,
    ];

    /// The stage's key, as a check names it and the view carries it.
    #[must_use]
    pub const fn key(self) -> &'static str {
        match self {
            Self::Merging => "merging",
            Self::Building => "building",
            Self::Testing => "testing",
            Self::Postgres => "postgres",
            Self::Landing => "landing",
        }
    }

    /// The stage named `key`, when it is one.
    #[must_use]
    pub fn from_key(key: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|stage| stage.key() == key)
    }

    /// What the QUEUE tab says of it, for a merge onto `target`.
    #[must_use]
    pub fn label(self, target: &str) -> String {
        match self {
            Self::Merging => format!("merging with {target}"),
            Self::Building => "building".to_string(),
            Self::Testing => "running tests".to_string(),
            Self::Postgres => "Postgres live tests".to_string(),
            Self::Landing => format!("landing on {target}"),
        }
    }

    /// Seconds the stage takes when no run measured it yet.
    #[must_use]
    pub const fn default_secs(self) -> u64 {
        match self {
            Self::Merging | Self::Landing => 30,
            Self::Building => 4 * 60,
            Self::Testing => 5 * 60,
            Self::Postgres => 2 * 60,
        }
    }
}

/// The step a running entry is on, and since when.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct StageMark {
    /// The step
    pub stage: Stage,
    /// When it started
    pub since: DateTime<Utc>,
}

/// How long a step of a run took.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct StageTime {
    /// The step
    pub stage: Stage,
    /// Whole seconds it took
    pub secs: u64,
}

/// The stage a check's output line marks: `queue-check: stage: <key>`,
/// with a known key; `None` for any other line.
#[must_use]
pub fn stage_in_line(line: &str) -> Option<Stage> {
    let key = line.trim().strip_prefix(STAGE_PREFIX)?;
    Stage::from_key(key.trim())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_check_marks_a_stage_with_a_known_key_on_its_own_line() {
        let cases = [
            ("queue-check: stage: postgres", Some(Stage::Postgres)),
            ("  queue-check: stage:testing  ", Some(Stage::Testing)),
            ("queue-check: stage: landing\r", Some(Stage::Landing)),
            ("queue-check: stage: deploying", None),
            ("queue-check: stage:", None),
            ("queue-check: note: postgres", None),
            ("echo queue-check: stage: postgres", None),
            ("", None),
        ];
        for (line, stage) in cases {
            assert_eq!(stage_in_line(line), stage, "{line:?}");
        }
    }

    #[test]
    fn every_stage_reads_back_from_its_key_and_says_its_target() {
        for stage in Stage::ALL {
            assert_eq!(Stage::from_key(stage.key()), Some(stage));
        }
        assert_eq!(Stage::Merging.label("main"), "merging with main");
        assert_eq!(Stage::Landing.label("dev"), "landing on dev");
        assert_eq!(
            serde_json::to_string(&Stage::Postgres).unwrap(),
            "\"postgres\""
        );
    }
}
