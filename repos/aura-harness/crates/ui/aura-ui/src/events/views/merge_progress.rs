//! How far a running merge has come and how long the waiting ones wait,
//! from the queue's estimate of a run ([`RunEstimateView`]). Pure, in
//! seconds: the renderer gives the elapsed times, the view the estimate.

use serde::{Deserialize, Serialize};

/// Landings measured before a time left or a wait is said.
pub const MEASURED_RUNS: u32 = 3;
/// Fewest seconds a step still running is said to have left.
const FLOOR_SECS: u64 = 15;
/// The most a running merge's progress reads: it is done only when it
/// lands.
const MOST: f64 = 0.99;

/// The step a running merge is on.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct MergeStepView {
    /// The step's key: `merging`, `building`, `testing`, `postgres`,
    /// `landing`
    pub key: String,
    /// What the QUEUE tab says of it: `running tests`
    pub label: String,
    /// When it started, RFC 3339
    pub since: String,
}

/// What one step of a run takes.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct StepEstimateView {
    /// The step's key
    pub key: String,
    /// Seconds it takes when it runs
    pub secs: u64,
    /// Seconds it adds to a run on average: a step only some runs have
    /// (aura-db's Postgres tests) adds less than it takes
    pub expected_secs: u64,
}

/// How long the queue's runs take, from its recent landings.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct RunEstimateView {
    /// Every step, in run order
    #[serde(default)]
    pub steps: Vec<StepEstimateView>,
    /// Seconds a whole run takes
    pub run_secs: u64,
    /// Landings it was measured over; 0 for the defaults
    #[serde(default)]
    pub samples: u32,
}

/// How far a running merge has come.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct RunProgress {
    /// Done, from 0 up to just below 1
    pub fraction: f64,
    /// Seconds it is thought to have left
    pub left_secs: u64,
}

impl RunProgress {
    /// The fraction as a whole percent, rounded down.
    #[must_use]
    pub fn percent(&self) -> u8 {
        #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
        let percent = (self.fraction * 100.0).floor().clamp(0.0, 99.0) as u8;
        percent
    }
}

impl RunEstimateView {
    /// Whether enough landings were measured to say a time left or a wait.
    #[must_use]
    pub const fn is_measured(&self) -> bool {
        self.samples >= MEASURED_RUNS
    }

    /// The progress of a merge `run_elapsed` seconds into its run and
    /// `step_elapsed` into the step `step`: what that step has left
    /// (never under a floor while it runs), and every later step's
    /// average. A step it doesn't know counts from the whole run.
    #[must_use]
    pub fn progress(&self, step: Option<&str>, run_elapsed: u64, step_elapsed: u64) -> RunProgress {
        let at = step.and_then(|key| self.steps.iter().position(|known| known.key == key));
        let left_secs = match at {
            Some(at) => {
                let current = &self.steps[at];
                let left = current
                    .secs
                    .saturating_sub(step_elapsed)
                    .max(floor(current.secs));
                let later: u64 = self.steps[at + 1..]
                    .iter()
                    .map(|step| step.expected_secs)
                    .sum();
                left + later
            }
            None => self
                .run_secs
                .saturating_sub(run_elapsed)
                .max(floor(self.run_secs)),
        };
        #[allow(clippy::cast_precision_loss)]
        let fraction = run_elapsed as f64 / (run_elapsed + left_secs).max(1) as f64;
        RunProgress {
            fraction: fraction.clamp(0.0, MOST),
            left_secs,
        }
    }

    /// Seconds the merge `position` in line (1 next) waits before it
    /// starts, the one running now having `running_left` left: that, and
    /// a whole run for each merge ahead of it.
    #[must_use]
    pub const fn wait_secs(&self, position: u32, running_left: u64) -> u64 {
        running_left + position.saturating_sub(1) as u64 * self.run_secs
    }
}

/// The fewest seconds a step of `secs` is said to have left.
fn floor(secs: u64) -> u64 {
    FLOOR_SECS.max(secs / 10)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn estimate() -> RunEstimateView {
        let step = |key: &str, secs: u64, expected_secs: u64| StepEstimateView {
            key: key.to_string(),
            secs,
            expected_secs,
        };
        RunEstimateView {
            steps: vec![
                step("merging", 30, 30),
                step("building", 240, 240),
                step("testing", 300, 300),
                step("postgres", 120, 30),
                step("landing", 30, 30),
            ],
            run_secs: 630,
            samples: 5,
        }
    }

    #[test]
    fn a_merge_mid_step_has_the_rest_of_it_and_every_later_step_left() {
        // 100 s into building, 130 s into the run.
        let progress = estimate().progress(Some("building"), 130, 100);
        assert_eq!(progress.left_secs, 140 + 300 + 30 + 30);
        assert_eq!(progress.percent(), 20, "130 of 630");
    }

    #[test]
    fn an_overrunning_step_stays_under_done_and_keeps_its_floor() {
        let progress = estimate().progress(Some("landing"), 5000, 900);
        assert_eq!(progress.left_secs, FLOOR_SECS);
        assert!(progress.fraction < 1.0);
        assert_eq!(progress.percent(), 99);
        let building = estimate().progress(Some("building"), 5000, 4000);
        assert_eq!(building.left_secs, 24 + 300 + 30 + 30, "a tenth of 240");
    }

    #[test]
    fn a_step_it_does_not_know_counts_from_the_whole_run() {
        let progress = estimate().progress(Some("deploying"), 330, 10);
        assert_eq!(progress.left_secs, 300);
        assert_eq!(estimate().progress(None, 0, 0).percent(), 0);
        let nothing = RunEstimateView::default().progress(None, 0, 0);
        assert_eq!((nothing.left_secs, nothing.percent()), (FLOOR_SECS, 0));
    }

    #[test]
    fn a_wait_is_what_runs_has_left_and_a_run_per_merge_ahead() {
        let estimate = estimate();
        assert_eq!(estimate.wait_secs(1, 200), 200);
        assert_eq!(estimate.wait_secs(3, 200), 200 + 2 * 630);
        assert_eq!(estimate.wait_secs(1, 0), 0, "next, with nothing running");
        assert!(estimate.is_measured());
        let fresh = RunEstimateView {
            samples: 2,
            ..estimate
        };
        assert!(!fresh.is_measured());
    }
}
