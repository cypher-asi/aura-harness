//! How long runs take, from the queue's recent landings: the estimate the
//! QUEUE tab draws a running entry's progress and the waits with.
//!
//! Medians, not means: one cold build of 25 minutes among warm ones of 3
//! would otherwise move every estimate. Only landings count; a failed
//! run stops wherever it failed and says nothing of a whole run.

use super::Stage;
use crate::entry::{MergeEntry, MergeStatus};

/// Landings the estimate is measured over, newest first.
pub const RECENT_RUNS: usize = 20;
/// Landings measured before the estimate says a time left or a wait.
pub const MEASURED_RUNS: usize = 3;

/// What one stage of a run takes.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct StageEstimate {
    /// The stage
    pub stage: Stage,
    /// Seconds it takes when it runs
    pub secs: u64,
    /// How often it runs, in thousandths of runs: aura-db's Postgres
    /// tests only run for some entries
    pub share_permille: u32,
}

impl StageEstimate {
    /// Seconds it adds to a run on average: [`Self::secs`] by its share.
    #[must_use]
    pub const fn expected_secs(&self) -> u64 {
        self.secs * self.share_permille as u64 / 1000
    }
}

/// How long runs take.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RunTimes {
    /// Landings it was measured over (0: the defaults)
    pub samples: usize,
    /// Seconds a whole run takes
    pub run_secs: u64,
    /// Every stage, in run order
    pub stages: Vec<StageEstimate>,
}

impl RunTimes {
    /// The estimate before any run is measured: each stage's
    /// [`Stage::default_secs`], every one but Postgres in every run.
    #[must_use]
    pub fn defaults() -> Self {
        let stages: Vec<StageEstimate> = Stage::ALL
            .into_iter()
            .map(|stage| StageEstimate {
                stage,
                secs: stage.default_secs(),
                share_permille: if stage == Stage::Postgres { 0 } else { 1000 },
            })
            .collect();
        Self {
            samples: 0,
            run_secs: stages.iter().map(StageEstimate::expected_secs).sum(),
            stages,
        }
    }

    /// The estimate from `entries`, any order: the [`RECENT_RUNS`]
    /// newest landings with a start and a finish. Stages come from those
    /// that recorded them; when none did (history from before stages were
    /// kept), the defaults scaled to the measured run.
    #[must_use]
    pub fn of_recent(entries: &[MergeEntry]) -> Self {
        let mut landed: Vec<(&MergeEntry, u64)> = entries
            .iter()
            .filter(|entry| entry.status == MergeStatus::Merged)
            .filter_map(|entry| Some((entry, run_secs(entry)?)))
            .collect();
        landed.sort_by_key(|(entry, _)| std::cmp::Reverse(entry.finished_at));
        landed.truncate(RECENT_RUNS);
        if landed.is_empty() {
            return Self::defaults();
        }
        let run = median(landed.iter().map(|(_, secs)| *secs).collect()).unwrap_or(0);
        let staged: Vec<&MergeEntry> = landed
            .iter()
            .map(|(entry, _)| *entry)
            .filter(|entry| !entry.stages.is_empty())
            .collect();
        let stages = if staged.is_empty() {
            scaled_defaults(run)
        } else {
            measured_stages(&staged)
        };
        Self {
            samples: landed.len(),
            run_secs: run,
            stages,
        }
    }

    /// Whether enough runs were measured to say a time left or a wait.
    #[must_use]
    pub const fn is_measured(&self) -> bool {
        self.samples >= MEASURED_RUNS
    }
}

/// Whole seconds `entry`'s last run took; `None` without both ends.
fn run_secs(entry: &MergeEntry) -> Option<u64> {
    let ran = entry.finished_at? - entry.started_at?;
    u64::try_from(ran.num_seconds()).ok()
}

/// The middle of `values` (the upper one of two); `None` when empty.
fn median(mut values: Vec<u64>) -> Option<u64> {
    values.sort_unstable();
    values.get(values.len() / 2).copied()
}

/// The defaults with each stage's time scaled so a run takes `run`.
fn scaled_defaults(run: u64) -> Vec<StageEstimate> {
    let defaults = RunTimes::defaults();
    let total = defaults.run_secs.max(1);
    defaults
        .stages
        .into_iter()
        .map(|stage| StageEstimate {
            secs: stage.secs * run / total,
            ..stage
        })
        .collect()
}

/// Each stage's median over the runs in `staged` that had it, and how
/// many of them had it. A stage none had keeps its default time.
fn measured_stages(staged: &[&MergeEntry]) -> Vec<StageEstimate> {
    let runs = u32::try_from(staged.len()).unwrap_or(u32::MAX).max(1);
    Stage::ALL
        .into_iter()
        .map(|stage| {
            let took: Vec<u64> = staged
                .iter()
                .filter_map(|entry| entry.stages.iter().find(|time| time.stage == stage))
                .map(|time| time.secs)
                .collect();
            let had = u32::try_from(took.len()).unwrap_or(u32::MAX);
            StageEstimate {
                stage,
                secs: median(took).unwrap_or_else(|| stage.default_secs()),
                share_permille: had.saturating_mul(1000) / runs,
            }
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::entry::{EntryId, Origin};
    use crate::progress::StageTime;
    use chrono::{DateTime, Duration, Utc};

    fn at(secs: i64) -> DateTime<Utc> {
        DateTime::from_timestamp(1_700_000_000 + secs, 0).unwrap_or_default()
    }

    /// An entry that ran from `start` for `secs`, ending as `status`,
    /// with `stages`.
    fn ran(
        seq: u64,
        start: i64,
        secs: i64,
        status: MergeStatus,
        stages: &[(Stage, u64)],
    ) -> MergeEntry {
        MergeEntry {
            id: EntryId::from_seq(seq),
            branch: format!("aura/b{seq}"),
            head: format!("h{seq}"),
            remote: None,
            origin: Origin::default(),
            status,
            enqueued_at: at(start),
            pushed_at: None,
            started_at: Some(at(start)),
            finished_at: Some(at(start) + Duration::seconds(secs)),
            updated_at: None,
            attempts: 1,
            detail: None,
            merged: None,
            files: Vec::new(),
            pr: None,
            failure: None,
            parked_at: None,
            superseded_by: None,
            stage: None,
            stages: stages
                .iter()
                .map(|&(stage, secs)| StageTime { stage, secs })
                .collect(),
        }
    }

    fn of(times: &RunTimes, stage: Stage) -> StageEstimate {
        *times
            .stages
            .iter()
            .find(|estimate| estimate.stage == stage)
            .unwrap()
    }

    #[test]
    fn with_no_landing_the_defaults_are_the_estimate() {
        let failed = ran(1, 0, 50, MergeStatus::Failed, &[]);
        let times = RunTimes::of_recent(&[failed]);
        assert_eq!(times, RunTimes::defaults());
        assert_eq!(times.samples, 0);
        assert!(!times.is_measured());
        assert_eq!(times.run_secs, 30 + 240 + 300 + 30, "Postgres in no run");
        assert_eq!(of(&times, Stage::Postgres).expected_secs(), 0);
    }

    #[test]
    fn a_run_is_the_median_of_the_landings_and_failures_say_nothing() {
        let entries = [
            ran(1, 0, 100, MergeStatus::Merged, &[]),
            ran(2, 1000, 3000, MergeStatus::Merged, &[]),
            ran(3, 5000, 200, MergeStatus::Merged, &[]),
            ran(4, 6000, 9, MergeStatus::Failed, &[]),
        ];
        let times = RunTimes::of_recent(&entries);
        assert_eq!(times.samples, 3);
        assert!(times.is_measured());
        assert_eq!(times.run_secs, 200, "one cold build moves nothing");
    }

    #[test]
    fn only_the_newest_landings_are_measured() {
        let mut entries: Vec<MergeEntry> = (0..30)
            .map(|n| {
                ran(
                    n,
                    i64::try_from(n).unwrap() * 1000,
                    900,
                    MergeStatus::Merged,
                    &[],
                )
            })
            .collect();
        // The ten oldest were quick; the twenty newest are not.
        for entry in entries.iter_mut().take(10) {
            entry.finished_at = entry.started_at.map(|at| at + Duration::seconds(10));
        }
        let times = RunTimes::of_recent(&entries);
        assert_eq!(times.samples, RECENT_RUNS);
        assert_eq!(times.run_secs, 900);
    }

    #[test]
    fn stages_are_measured_where_runs_recorded_them_with_postgres_by_its_share() {
        use Stage::{Building, Postgres, Testing};
        // Merging, building, tests, Postgres (0: none), landing, per run.
        let runs: [[u64; 5]; 4] = [
            [20, 100, 250, 0, 30],
            [40, 120, 200, 200, 40],
            [30, 140, 300, 0, 30],
            [30, 110, 280, 0, 30],
        ];
        let entries: Vec<MergeEntry> = (0_i64..)
            .zip(runs)
            .map(|(n, secs)| {
                let stages: Vec<(Stage, u64)> = Stage::ALL
                    .into_iter()
                    .zip(secs)
                    .filter(|&(_, secs)| secs > 0)
                    .collect();
                let total = i64::try_from(secs.iter().sum::<u64>()).unwrap();
                let seq = u64::try_from(n).unwrap();
                ran(seq, n * 1000, total, MergeStatus::Merged, &stages)
            })
            .collect();
        let times = RunTimes::of_recent(&entries);
        assert_eq!(times.samples, 4);
        assert_eq!(of(&times, Building).secs, 120);
        assert_eq!(of(&times, Testing).secs, 280);
        assert_eq!(of(&times, Building).share_permille, 1000);
        let postgres = of(&times, Postgres);
        assert_eq!((postgres.secs, postgres.share_permille), (200, 250));
        assert_eq!(postgres.expected_secs(), 50);
    }

    #[test]
    fn history_without_stages_scales_the_defaults_to_the_measured_run() {
        let entries = [
            ran(1, 0, 1200, MergeStatus::Merged, &[]),
            ran(2, 2000, 1200, MergeStatus::Merged, &[]),
        ];
        let times = RunTimes::of_recent(&entries);
        assert_eq!(times.run_secs, 1200);
        assert_eq!(of(&times, Stage::Building).secs, 480, "twice the default");
        let total: u64 = times.stages.iter().map(StageEstimate::expected_secs).sum();
        assert_eq!(total, 1200);
    }
}
