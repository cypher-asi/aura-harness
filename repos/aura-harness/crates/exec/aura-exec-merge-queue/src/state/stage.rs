//! The step each running entry is on ([`crate::progress`]), and how long
//! each step of its run took.
//!
//! A run's steps live on the entry while it runs: [`QueueState::mark_stage`]
//! moves it on, and the time of the step it leaves is added to its
//! `stages`. A run that lands or fails closes its last step and keeps
//! them all, so later estimates can read them; a run put back (a hold, a
//! crash, a batch that didn't get to it) forgets them, as it starts over.

use super::QueueState;
use crate::entry::{MergeEntry, MergeStatus};
use crate::progress::{Stage, StageMark, StageTime};
use chrono::{DateTime, Utc};

impl QueueState {
    /// Move every running entry on to `stage` at `now`; returns whether
    /// any moved. An entry already on `stage` stays as it is.
    pub fn mark_stage(&mut self, stage: Stage, now: DateTime<Utc>) -> bool {
        let mut moved = false;
        for entry in &mut self.entries {
            if entry.status != MergeStatus::Running
                || entry.stage.is_some_and(|mark| mark.stage == stage)
            {
                continue;
            }
            close_stage(entry, now);
            entry.stage = Some(StageMark { stage, since: now });
            moved = true;
        }
        moved
    }
}

/// End the step `entry` is on at `now`, adding its time to the entry's
/// `stages` (summed with an earlier time of the same step).
pub(super) fn close_stage(entry: &mut MergeEntry, now: DateTime<Utc>) {
    let Some(mark) = entry.stage.take() else {
        return;
    };
    let secs = u64::try_from((now - mark.since).num_seconds()).unwrap_or(0);
    match entry
        .stages
        .iter_mut()
        .find(|time| time.stage == mark.stage)
    {
        Some(time) => time.secs += secs,
        None => entry.stages.push(StageTime {
            stage: mark.stage,
            secs,
        }),
    }
}

/// Forget `entry`'s steps: its run starts over.
pub(super) fn clear_stages(entry: &mut MergeEntry) {
    entry.stage = None;
    entry.stages.clear();
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::entry::{MergeRequest, Origin, QueuedPush};
    use crate::report::{Hold, HoldKind};
    use crate::state::RunOutcome;

    fn at(secs: i64) -> DateTime<Utc> {
        DateTime::from_timestamp(1_700_000_000 + secs, 0).unwrap_or_default()
    }

    fn queued(branch: &str) -> QueueState {
        let mut state = QueueState::default();
        state.enqueue(
            MergeRequest {
                push: QueuedPush {
                    branch: branch.to_string(),
                    head: "h1".to_string(),
                    remote: None,
                },
                origin: Origin::default(),
            },
            at(0),
        );
        state
    }

    fn times(state: &QueueState) -> Vec<(Stage, u64)> {
        state.entries[0]
            .stages
            .iter()
            .map(|time| (time.stage, time.secs))
            .collect()
    }

    #[test]
    fn only_a_running_entry_moves_and_each_step_it_leaves_is_timed() {
        let mut state = queued("aura/a");
        assert!(!state.mark_stage(Stage::Merging, at(1)), "nothing runs");
        assert_eq!(state.entries[0].stage, None);
        let id = state.claim_next(at(10)).unwrap().id;
        assert!(state.mark_stage(Stage::Merging, at(10)));
        assert!(!state.mark_stage(Stage::Merging, at(15)), "already there");
        assert!(state.mark_stage(Stage::Building, at(40)));
        assert!(state.mark_stage(Stage::Testing, at(100)));
        assert_eq!(
            state.entries[0].stage,
            Some(StageMark {
                stage: Stage::Testing,
                since: at(100)
            })
        );
        assert_eq!(times(&state), [(Stage::Merging, 30), (Stage::Building, 60)]);
        state.mark_stage(Stage::Landing, at(400));
        let merged = RunOutcome::Merged {
            merged: "m".to_string(),
            note: "landed".to_string(),
            pr: None,
        };
        let done = state.finish(&id, merged, at(420)).unwrap();
        assert_eq!(done.stage, None, "a finished run is on no step");
        assert_eq!(
            times(&state),
            [
                (Stage::Merging, 30),
                (Stage::Building, 60),
                (Stage::Testing, 300),
                (Stage::Landing, 20)
            ]
        );
    }

    #[test]
    fn a_new_run_a_hold_and_a_crash_forget_the_steps() {
        let mut state = queued("aura/a");
        let id = state.claim_next(at(0)).unwrap().id;
        state.mark_stage(Stage::Building, at(5));
        let hold = Hold {
            reason: "login expired".to_string(),
            kind: HoldKind::ForgeUnavailable,
            since: at(9),
            retry_at: at(9),
            target_tip: None,
            tests: Vec::new(),
            excerpt: None,
            suspects: Vec::new(),
        };
        state.finish(&id, RunOutcome::Held(hold), at(9));
        assert_eq!(state.entries[0].stage, None);
        assert!(state.entries[0].stages.is_empty());

        state.claim_next(at(20)).unwrap();
        state.mark_stage(Stage::Testing, at(30));
        state.mark_stage(Stage::Landing, at(50));
        state.recover(at(60), 5);
        assert_eq!(state.entries[0].status, MergeStatus::Queued);
        assert_eq!(state.entries[0].stage, None);
        assert!(state.entries[0].stages.is_empty());

        // Steps left over from an earlier run never reach the next.
        state.entries[0].stages.push(StageTime {
            stage: Stage::Merging,
            secs: 9,
        });
        state.claim_next(at(70)).unwrap();
        assert!(state.entries[0].stages.is_empty());
    }
}
