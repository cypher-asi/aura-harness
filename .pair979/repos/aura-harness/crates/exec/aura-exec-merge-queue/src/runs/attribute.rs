//! How a run's end reads as an outcome and a cause: whose fault it was.
//!
//! Pure: the processor hands in how the run ended and what the
//! integrator saw ([`RunFacts`]), and gets a [`Verdict`] back.
//!
//! - A failed check of an entry run on its own is the entry's
//!   ([`RunCause::Entry`]): the diagnosis (`integrate/diagnose.rs`)
//!   already passed flaky tests and held for a broken target.
//! - A failed batch is the batch's ([`RunCause::Batch`]); the rounds
//!   that narrow it down name the culprit with their own causes.
//! - Runner and infrastructure trouble never fails an entry: the
//!   integrator holds for it (`integrate/trouble.rs`), so such a run is
//!   `held` with cause [`RunCause::Runner`] or [`RunCause::Forge`]. A
//!   [`FailureKind::Other`] left is an error the queue doesn't recognize,
//!   and stays [`RunCause::Other`].
//! - A failure's verdict carries what its step printed (its excerpt, else
//!   its reason past the first line), and a hold's what held the queue,
//!   so the record keeps the error and not only its first line.

use super::{RunCause, RunFacts, RunResult};
use crate::batch::BatchOutcome;
use crate::report::{Failure, FailureKind, Hold, HoldKind};
use crate::state::RunOutcome;
use crate::tree::{GroupFate, LeafCheck, RoundOutcome};

/// How a run ended, and why.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub(crate) struct Verdict {
    pub(crate) outcome: RunResult,
    pub(crate) cause: RunCause,
    /// Tests that failed, or were flaky
    pub(crate) tests: Vec<String>,
    /// Files that conflicted
    pub(crate) files: Vec<String>,
    pub(crate) reason: String,
    /// What the failed step printed (a check's output, or what held the
    /// queue); the record keeps its end
    pub(crate) output: Option<String>,
    /// The target's commit after the run, when it landed
    pub(crate) landed: Option<String>,
    pub(crate) landed_entries: u32,
}

impl Verdict {
    fn new(outcome: RunResult, cause: RunCause, reason: impl Into<String>) -> Self {
        Self {
            outcome,
            cause,
            reason: reason.into(),
            ..Self::default()
        }
    }

    /// The run's entries went back after `failure` stopped them, as a
    /// batch: the batch's fault, its tests named.
    fn batch_failed(outcome: RunResult, failure: &Failure) -> Self {
        Self {
            tests: failure.tests.clone(),
            files: failure.files.clone(),
            output: output_of(failure),
            ..Self::new(outcome, RunCause::Batch, failure.reason.clone())
        }
    }

    /// `outcomes` landed, the last one's commit the target's.
    fn with_landed(mut self, outcomes: &[RunOutcome]) -> Self {
        self.landed_entries = u32::try_from(outcomes.len()).unwrap_or(u32::MAX);
        self.landed = outcomes.iter().rev().find_map(|outcome| match outcome {
            RunOutcome::Merged { merged, .. } => Some(merged.clone()),
            _ => None,
        });
        self
    }
}

/// The cause a failure of `kind` of an entry run on its own has.
const fn failure_cause(kind: FailureKind) -> RunCause {
    match kind {
        FailureKind::Conflict => RunCause::Conflict,
        FailureKind::Check => RunCause::Entry,
        FailureKind::Refused => RunCause::Forge,
        FailureKind::Cancelled => RunCause::Cancelled,
        FailureKind::Other => RunCause::Other,
    }
}

/// The cause a hold of `kind` has.
const fn hold_cause(kind: HoldKind) -> RunCause {
    match kind {
        HoldKind::TargetBroken => RunCause::TargetBroken,
        HoldKind::ForgeUnavailable => RunCause::Forge,
        HoldKind::LeaseLost => RunCause::Lease,
        HoldKind::Runner => RunCause::Runner,
        HoldKind::Systemic => RunCause::Other,
        HoldKind::Unknown => RunCause::Unknown,
    }
}

/// What `failure` printed: its excerpt, else what its reason says after
/// its first line; `None` when that is empty.
fn output_of(failure: &Failure) -> Option<String> {
    failure
        .excerpt
        .clone()
        .or_else(|| {
            let (_, rest) = failure.reason.split_once('\n')?;
            Some(rest.to_string())
        })
        .filter(|output| !output.trim().is_empty())
}

/// A run that ran into `hold`.
fn held(hold: &Hold) -> Verdict {
    Verdict {
        tests: hold.tests.clone(),
        output: hold.excerpt.clone(),
        ..Verdict::new(RunResult::Held, hold_cause(hold.kind), hold.reason.clone())
    }
}

/// An entry run on its own that ended as `outcome`, the integrator having
/// seen `facts`; `timed_out` when it was cut off at its time limit.
pub(crate) fn single(outcome: &RunOutcome, facts: &RunFacts, timed_out: bool) -> Verdict {
    match outcome {
        RunOutcome::Merged { note, .. } => {
            let cause = if facts.flaky.is_empty() {
                RunCause::Clean
            } else {
                RunCause::Flaky
            };
            Verdict {
                tests: facts.flaky.clone(),
                ..Verdict::new(RunResult::Landed, cause, note.clone())
            }
            .with_landed(std::slice::from_ref(outcome))
        }
        RunOutcome::Failed(failure) => {
            let cause = if timed_out {
                RunCause::Timeout
            } else {
                failure_cause(failure.kind)
            };
            Verdict {
                tests: failure.tests.clone(),
                files: failure.files.clone(),
                output: output_of(failure),
                ..Verdict::new(RunResult::Failed, cause, failure.reason.clone())
            }
        }
        RunOutcome::Held(hold) => held(hold),
        RunOutcome::Requeued(why) => {
            Verdict::new(RunResult::Requeued, RunCause::Outside, why.clone())
        }
    }
}

/// A batch or pipeline that ended as `outcome`; `timed_out` when it was
/// cut off at its time limit.
pub(crate) fn batch(outcome: &BatchOutcome, timed_out: bool) -> Verdict {
    match outcome {
        BatchOutcome::Landed(outcomes) if outcomes.is_empty() => Verdict::new(
            RunResult::Requeued,
            RunCause::Other,
            "no entry of the batch landed; the next runs on its own",
        ),
        BatchOutcome::Landed(outcomes) => {
            Verdict::new(RunResult::Landed, RunCause::Clean, "landed as a batch")
                .with_landed(outcomes)
        }
        BatchOutcome::Partly {
            landed, failure, ..
        } => Verdict::batch_failed(RunResult::Partly, failure).with_landed(landed),
        BatchOutcome::Failed { failure, .. } => Verdict::batch_failed(RunResult::Split, failure),
        BatchOutcome::Held(hold) => held(hold),
        BatchOutcome::Settled(settled) => Verdict::new(
            RunResult::Requeued,
            RunCause::Outside,
            format!(
                "{} of the batch landed or lost their branch outside the queue; the others are \
                 batched again",
                settled.len()
            ),
        ),
        BatchOutcome::Moved => Verdict::new(
            RunResult::Requeued,
            RunCause::Outside,
            "the target moved under every try of the batch; it is batched again",
        ),
        BatchOutcome::Single if timed_out => Verdict::new(
            RunResult::Requeued,
            RunCause::Timeout,
            "the batch ran past its time limit",
        ),
        BatchOutcome::Single => Verdict::new(
            RunResult::Requeued,
            RunCause::Other,
            "no batch could be built; the next runs on its own",
        ),
    }
}

/// A round of a tree that ended as `outcome`; `timed_out` when it was
/// cut off at its time limit.
pub(crate) fn round(outcome: &RoundOutcome, timed_out: bool) -> Verdict {
    if let Some(hold) = &outcome.held {
        return held(hold);
    }
    if timed_out {
        return Verdict::new(
            RunResult::Requeued,
            RunCause::Timeout,
            "the round ran past its time limit",
        );
    }
    let landed: Vec<RunOutcome> = outcome
        .root
        .iter()
        .filter_map(|fate| match fate {
            GroupFate::Landed(outcomes) => Some(outcomes.clone()),
            _ => None,
        })
        .flatten()
        .collect();
    let root_failure = outcome.root.iter().find_map(|fate| match fate {
        GroupFate::Failed(failure) => Some(failure.clone()),
        GroupFate::Conflicted => Some(Failure::new(
            FailureKind::Conflict,
            "a group would not merge with the groups before it",
        )),
        _ => None,
    });
    let failure = root_failure.or_else(|| {
        outcome.leaves.iter().find_map(|leaf| match &leaf.check {
            LeafCheck::Failed(failure) => Some(failure.clone()),
            _ => None,
        })
    });
    match (failure, landed.is_empty()) {
        (Some(failure), false) => {
            Verdict::batch_failed(RunResult::Partly, &failure).with_landed(&landed)
        }
        (Some(failure), true) => Verdict::batch_failed(RunResult::Split, &failure),
        (None, false) => {
            Verdict::new(RunResult::Landed, RunCause::Clean, "the root landed").with_landed(&landed)
        }
        (None, true) => Verdict::new(
            RunResult::Requeued,
            RunCause::Clean,
            "nothing failed; the leaves' groups wait for the root",
        ),
    }
}

/// A run cut off for `cause`, saying `why`.
pub(crate) fn interrupted(cause: RunCause, why: &str) -> Verdict {
    Verdict::new(RunResult::Interrupted, cause, why)
}

#[cfg(test)]
mod tests;
