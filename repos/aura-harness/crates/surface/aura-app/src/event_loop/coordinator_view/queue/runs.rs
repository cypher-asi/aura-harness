//! `queue_status`'s `recent_runs` and `run_stats`: the merge queue's own
//! record of its runs ([`aura_exec_merge_queue::runs`]), so a coordinator
//! can tell what fails and why (the entry, a broken main, a flaky test,
//! the runner) and what each cause costs, without reading GitHub.

use aura_exec_merge_queue::{RoundTally, RunCause, RunRecord, RunResult};
use chrono::{DateTime, Utc};
use serde_json::{json, Map, Value};
use std::collections::BTreeMap;

/// Runs `queue_status` lists when it is asked for no `runs`.
pub(crate) const DEFAULT_RUNS: usize = 10;
/// Most runs it lists, and reads.
pub(crate) const MAX_RUNS: usize = 50;
/// Failing tests named per run.
const RUN_TESTS: usize = 3;
/// Conflicted files named per run.
const RUN_FILES: usize = 5;

/// The first 8 characters of `sha`.
fn short(sha: Option<&str>) -> Option<String> {
    sha.map(|sha| sha.chars().take(8).collect())
}

/// Whole seconds of `ms` milliseconds.
const fn seconds(ms: u64) -> u64 {
    ms / 1000
}

/// `run` as `recent_runs` lists it.
fn run_json(run: &RunRecord) -> Value {
    let steps: Map<String, Value> = run
        .steps
        .iter()
        .filter_map(|step| {
            let took = step.took()?.num_seconds().max(0);
            Some((step.stage.label().to_string(), json!(took)))
        })
        .collect();
    json!({
        "run": format!("r{}", run.seq),
        "by": run.by,
        "kind": run.kind.label(),
        "round": run.round,
        "entries": run.entries.iter().map(|entry| json!({
            "id": entry.id.to_string(),
            "pr": entry.pr,
        })).collect::<Vec<_>>(),
        "base": short(run.base.as_deref()),
        "merge": short(run.merge.as_deref()),
        "landed": short(run.landed.as_deref()),
        "started_at": run.started_at.to_rfc3339(),
        "ended_at": run.ended_at.to_rfc3339(),
        "seconds": seconds(run.took_ms),
        "steps": steps,
        "outcome": run.outcome.label(),
        "cause": run.cause.label(),
        "tests": run.tests.iter().take(RUN_TESTS).collect::<Vec<_>>(),
        "files": run.files.iter().take(RUN_FILES).collect::<Vec<_>>(),
        "reason": run.reason,
        "tally": run.tally,
    })
}

/// The newest `take` of `runs` (newest first), as `recent_runs` lists
/// them.
#[must_use]
pub(crate) fn recent_runs(runs: &[RunRecord], take: usize) -> Vec<Value> {
    runs.iter().take(take.min(MAX_RUNS)).map(run_json).collect()
}

/// Counts and minutes over `runs`: how many there are and since when,
/// how many ended each way and for each cause, how many failed (a run's
/// own failure or a failed batch), and the minutes each cause took.
#[must_use]
pub(crate) fn run_stats(runs: &[RunRecord]) -> Value {
    let mut outcomes: BTreeMap<&str, u64> = BTreeMap::new();
    let mut causes: BTreeMap<&str, u64> = BTreeMap::new();
    let mut ms_by_cause: BTreeMap<&str, u64> = BTreeMap::new();
    for run in runs {
        *outcomes.entry(run.outcome.label()).or_default() += 1;
        *causes.entry(run.cause.label()).or_default() += 1;
        *ms_by_cause.entry(run.cause.label()).or_default() += run.took_ms;
    }
    let minutes: BTreeMap<&str, u64> = ms_by_cause
        .into_iter()
        .map(|(cause, ms)| (cause, ms / 60_000))
        .collect();
    let not_clean = runs
        .iter()
        .filter(|run| !matches!(run.cause, RunCause::Clean | RunCause::Flaky))
        .count();
    let since: Option<DateTime<Utc>> = runs.iter().map(|run| run.started_at).min();
    json!({
        "runs": runs.len(),
        "since": since.map(|at| at.to_rfc3339()),
        "failed": runs.iter().filter(|run| failed(run.outcome)).count(),
        "not_clean": not_clean,
        "by_outcome": outcomes,
        "by_cause": causes,
        "minutes_by_cause": minutes,
        "tree": tree_stats(runs),
    })
}

/// The tree rounds' tallies over `runs`, summed, and the share of the
/// root's judged groups that failed or wouldn't merge: how often groups
/// that passed their leaves break each other. `null` without a round.
fn tree_stats(runs: &[RunRecord]) -> Value {
    let mut sum = RoundTally::default();
    let mut rounds = 0_u32;
    for tally in runs.iter().filter_map(|run| run.tally) {
        rounds += 1;
        sum.root_landed += tally.root_landed;
        sum.root_failed += tally.root_failed;
        sum.root_conflicted += tally.root_conflicted;
        sum.root_waiting += tally.root_waiting;
        sum.leaves_passed += tally.leaves_passed;
        sum.leaves_failed += tally.leaves_failed;
        sum.leaves_untested += tally.leaves_untested;
    }
    if rounds == 0 {
        return Value::Null;
    }
    let broke = sum.root_failed + sum.root_conflicted;
    let judged = sum.root_landed + broke;
    let rate = (judged > 0).then(|| f64::from(broke) / f64::from(judged));
    json!({
        "rounds": rounds,
        "levels": sum,
        "root_break_rate": rate.map(|rate| (rate * 1000.0).round() / 1000.0),
    })
}

/// Whether a run that ended as `outcome` failed: its entry, or its batch.
const fn failed(outcome: RunResult) -> bool {
    matches!(
        outcome,
        RunResult::Failed | RunResult::Split | RunResult::Partly
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use aura_exec_merge_queue::live::{Stage, StageMark};
    use aura_exec_merge_queue::{EntryId, RunEntry, RunKind};
    use chrono::TimeZone;

    fn run(seq: u64, outcome: RunResult, cause: RunCause, minutes: i64) -> RunRecord {
        let started_at = Utc.with_ymd_and_hms(2026, 12, 4, 12, 0, 0).unwrap()
            + chrono::Duration::minutes(i64::try_from(seq).unwrap() * 10);
        let ended_at = started_at + chrono::Duration::minutes(minutes);
        RunRecord {
            seq,
            by: Some("runner:a".to_string()),
            kind: RunKind::Batch,
            round: Some(2),
            entries: vec![RunEntry {
                id: EntryId::new(format!("q{seq}")),
                branch: "aura/x".to_string(),
                head: "h".to_string(),
                pr: Some(500 + seq),
                attempt: 1,
            }],
            base: Some("0123456789abcdef".to_string()),
            merge: Some("fedcba9876543210".to_string()),
            landed: None,
            landed_entries: 0,
            started_at,
            ended_at,
            took_ms: u64::try_from(minutes).unwrap() * 60_000,
            steps: vec![StageMark {
                stage: Stage::Test,
                started_at,
                ended_at: Some(started_at + chrono::Duration::seconds(95)),
                passed: Some(false),
            }],
            outcome,
            cause,
            tests: (0..5).map(|n| format!("t{n}")).collect(),
            files: Vec::new(),
            reason: "it failed".to_string(),
            tally: None,
        }
    }

    #[test]
    fn a_run_lists_its_entries_commits_times_outcome_and_cause() {
        let runs = [run(7, RunResult::Failed, RunCause::Entry, 6)];
        let listed = recent_runs(&runs, DEFAULT_RUNS);
        let first = &listed[0];
        assert_eq!(first["run"], "r7");
        assert_eq!(first["by"], "runner:a");
        assert_eq!(first["kind"], "batch");
        assert_eq!(first["round"], 2);
        assert_eq!(first["entries"][0]["id"], "q7");
        assert_eq!(first["entries"][0]["pr"], 507);
        assert_eq!(first["base"], "01234567");
        assert_eq!(first["merge"], "fedcba98");
        assert_eq!(first["landed"], Value::Null);
        assert_eq!(first["seconds"], 360);
        assert_eq!(first["steps"]["test"], 95);
        assert_eq!(first["outcome"], "failed");
        assert_eq!(first["cause"], "entry");
        assert_eq!(first["tests"].as_array().unwrap().len(), RUN_TESTS);
        assert_eq!(first["reason"], "it failed");
    }

    #[test]
    fn the_stats_count_outcomes_and_causes_and_sum_minutes_per_cause() {
        let runs = [
            run(4, RunResult::Landed, RunCause::Clean, 5),
            run(3, RunResult::Held, RunCause::TargetBroken, 9),
            run(2, RunResult::Split, RunCause::Batch, 12),
            run(1, RunResult::Failed, RunCause::Entry, 7),
        ];
        let stats = run_stats(&runs);
        assert_eq!(stats["runs"], 4);
        assert_eq!(stats["failed"], 2);
        assert_eq!(stats["not_clean"], 3);
        assert_eq!(stats["since"], runs[3].started_at.to_rfc3339());
        assert_eq!(stats["by_outcome"]["landed"], 1);
        assert_eq!(stats["by_cause"]["target_broken"], 1);
        assert_eq!(stats["minutes_by_cause"]["batch"], 12);
        assert_eq!(stats["minutes_by_cause"]["entry"], 7);
        assert_eq!(recent_runs(&runs, 2).len(), 2, "cut to what was asked");
    }

    #[test]
    fn tree_rounds_sum_their_levels_and_give_the_roots_break_rate() {
        let round = |root_landed, root_failed, root_conflicted| RunRecord {
            kind: RunKind::Tree,
            tally: Some(RoundTally {
                root_landed,
                root_failed,
                root_conflicted,
                leaves_passed: 3,
                ..RoundTally::default()
            }),
            ..run(1, RunResult::Partly, RunCause::Batch, 5)
        };
        let runs = [
            round(3, 1, 0),
            round(2, 0, 1),
            run(1, RunResult::Landed, RunCause::Clean, 5),
        ];
        let tree = &run_stats(&runs)["tree"];
        assert_eq!(tree["rounds"], 2);
        assert_eq!(tree["levels"]["root_landed"], 5);
        assert_eq!(tree["levels"]["leaves_passed"], 6);
        assert_eq!(tree["root_break_rate"], 0.286, "2 of 7 judged groups");
        assert_eq!(
            run_stats(&runs[2..])["tree"],
            Value::Null,
            "no round, no tree"
        );
    }

    #[test]
    fn no_runs_list_nothing_and_count_zero() {
        assert!(recent_runs(&[], DEFAULT_RUNS).is_empty());
        let stats = run_stats(&[]);
        assert_eq!(stats["runs"], 0);
        assert_eq!(stats["since"], Value::Null);
        assert_eq!(stats["by_cause"], json!({}));
    }
}
