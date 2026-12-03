//! What the QUEUE tab draws live from a repo's queue: the step each
//! running entry is on, each waiting entry's place in line, and how long
//! runs take (`docs/software-factory.md` §5, Live progress).

use aura_exec_merge_queue::{EntryId, MergeEntry, MergeStatus, RunTimes};
use aura_ui::events::{MergeStepView, RunEstimateView, StepEstimateView};
use std::collections::HashMap;

/// How long runs take, measured over the landings in `entries` (the
/// page the tab is sent, up to a hundred finished merges).
pub(super) fn estimate_view(entries: &[MergeEntry]) -> RunEstimateView {
    let times = RunTimes::of_recent(entries);
    RunEstimateView {
        steps: times
            .stages
            .iter()
            .map(|stage| StepEstimateView {
                key: stage.stage.key().to_string(),
                secs: stage.secs,
                expected_secs: stage.expected_secs(),
            })
            .collect(),
        run_secs: times.run_secs,
        samples: u32::try_from(times.samples).unwrap_or(u32::MAX),
    }
}

/// The step `entry` is on, said for a merge onto `target`; `None` unless
/// it runs and the queue said its step.
pub(super) fn step_view(entry: &MergeEntry, target: &str) -> Option<MergeStepView> {
    if entry.status != MergeStatus::Running {
        return None;
    }
    let mark = entry.stage?;
    Some(MergeStepView {
        key: mark.stage.key().to_string(),
        label: mark.stage.label(target),
        since: mark.since.to_rfc3339(),
    })
}

/// Each waiting entry's place in line in `entries` (oldest first, the
/// order the queue claims them in), 1 next. A parked entry waits on the
/// target, not in line, and has none.
pub(super) fn positions(entries: &[MergeEntry]) -> HashMap<EntryId, u32> {
    entries
        .iter()
        .filter(|entry| entry.status == MergeStatus::Queued && entry.parked_at.is_none())
        .zip(1..)
        .map(|(entry, position)| (entry.id.clone(), position))
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use aura_exec_merge_queue::{MergeRequest, Origin, QueueState, QueuedPush, RunOutcome, Stage};
    use chrono::{DateTime, Utc};

    fn at(secs: i64) -> DateTime<Utc> {
        DateTime::from_timestamp(1_700_000_000 + secs, 0).unwrap_or_default()
    }

    fn queued(state: &mut QueueState, branch: &str) {
        state.enqueue(
            MergeRequest {
                push: QueuedPush {
                    branch: branch.to_string(),
                    head: format!("h-{branch}"),
                    remote: None,
                },
                origin: Origin::default(),
            },
            at(0),
        );
    }

    /// `a` landed after 600 s, `b` runs on its tests, `c` is parked, `d`
    /// and `e` wait.
    fn queue() -> QueueState {
        let mut state = QueueState::default();
        for branch in ["a", "b", "c", "d", "e"] {
            queued(&mut state, branch);
        }
        let a = state.claim_next(at(10)).unwrap().id;
        state.mark_stage(Stage::Building, at(10));
        let merged = RunOutcome::Merged {
            merged: "m".to_string(),
            note: "landed".to_string(),
            pr: None,
        };
        state.finish(&a, merged, at(610));
        state.entries[2].parked_at = Some("tip".to_string());
        state.claim_next(at(700)).unwrap();
        state.mark_stage(Stage::Testing, at(760));
        state
    }

    #[test]
    fn only_waiting_entries_in_line_are_numbered_in_claim_order() {
        let state = queue();
        let positions = positions(&state.entries);
        let of = |branch: &str| {
            let entry = state
                .entries
                .iter()
                .find(|entry| entry.branch == branch)
                .unwrap();
            positions.get(&entry.id).copied()
        };
        assert_eq!(
            ["a", "b", "c", "d", "e"].map(of),
            [None, None, None, Some(1), Some(2)]
        );
    }

    #[test]
    fn a_step_shows_only_while_its_entry_runs() {
        let state = queue();
        let running = step_view(&state.entries[1], "main").unwrap();
        assert_eq!(running.key, "testing");
        assert_eq!(running.label, "running tests");
        assert_eq!(running.since, at(760).to_rfc3339());
        assert_eq!(step_view(&state.entries[0], "main"), None, "landed");
        assert_eq!(step_view(&state.entries[3], "main"), None, "waiting");
    }

    #[test]
    fn the_estimate_is_measured_over_the_landings_shown() {
        let state = queue();
        let estimate = estimate_view(&state.entries);
        assert_eq!((estimate.samples, estimate.run_secs), (1, 600));
        assert!(!estimate.is_measured());
        let building = estimate.steps.iter().find(|step| step.key == "building");
        assert_eq!(building.map(|step| step.secs), Some(600));
        let none = estimate_view(&[]);
        assert_eq!(none.samples, 0);
        assert_eq!(none.steps.len(), 5);
    }
}
