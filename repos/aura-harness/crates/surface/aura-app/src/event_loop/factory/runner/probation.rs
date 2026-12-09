//! A runner on a new aura build is on probation until it lands an entry
//! (`docs/merge-queue-runner.md` §3, "Upgrade probation"). A build that
//! lands nothing while runs keep ending in trouble the build before
//! didn't have is rejected, and the runner is put back on the build
//! before ([`super::rollback`]).
//!
//! ## Invariants
//!
//! - Probation starts at the poll that first finds the runner's node on
//!   a new build that is the hub's, and remembers the build it ran
//!   before. It ends when a run that started since lands, or when the
//!   node is found on another build.
//! - Only the runner's runs that started on probation count, oldest
//!   first ([`judge`]). A run in trouble ([`trouble_of`]: held for the
//!   runner, cut off for stalling, at its time limit or for trouble on its
//!   machine, or a failure a run of another branch also ended with)
//!   counts one, unless the runner's runs before probation, back to their
//!   last landing, had the same trouble: that is the build before's too,
//!   and starts the count again, as any other failure does. A run put
//!   back, held for another reason or cut off by a restart doesn't count.
//! - At [`PROBATION_TROUBLES`] the build is rejected ([`Rejected`]): the
//!   supervisor rolls the runner back ([`super::supervisor::Action::RollBack`])
//!   and doesn't offer it that build again until the hub's build changes.

use super::supervisor::{Action, Facts, Ladder};
use aura_exec_merge_queue::live::StageMark;
use aura_exec_merge_queue::{normalise_cause, RunCause, RunRecord, RunResult};
use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};

/// Runs in trouble in a row, landing nothing, that reject a new build.
pub(super) const PROBATION_TROUBLES: usize = 3;
/// The newest runs read while a runner is on probation.
pub(super) const PROBATION_RUNS: usize = 50;

/// A runner's new build, on probation.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub(super) struct Probation {
    /// The build its node runs now
    pub(super) build: String,
    /// The build it ran before, which a rollback puts back
    #[serde(default)]
    pub(super) previous: Option<String>,
    /// When it was first found on it
    pub(super) since: DateTime<Utc>,
}

/// A build that failed its probation.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub(super) struct Rejected {
    /// The build
    pub(super) build: String,
    /// The build put back in its place
    #[serde(default)]
    pub(super) previous: Option<String>,
    /// Why it was rejected
    pub(super) why: String,
}

/// What a runner's probation found so far.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) enum Verdict {
    /// Nothing landed yet, and not enough went wrong
    OnProbation,
    /// A run landed
    Passed,
    /// It is rejected, for the reason given
    Rejected(String),
}

/// Follow the build `facts` find the runner's node on, starting and
/// ending probation as it changes, and end a rejection once the hub's
/// build is another; then [`Action::RollBack`] when the build on
/// probation is rejected.
pub(super) fn review(facts: &Facts, ladder: &mut Ladder) -> Option<Action> {
    follow(facts, ladder);
    let probation = ladder.probation.as_ref()?;
    match judge(probation, &facts.runs) {
        Verdict::OnProbation => None,
        Verdict::Passed => {
            ladder.probation = None;
            None
        }
        Verdict::Rejected(why) => {
            let probation = ladder.probation.take()?;
            ladder.rejected = Some(Rejected {
                build: probation.build.clone(),
                previous: probation.previous.clone(),
                why: why.clone(),
            });
            Some(Action::RollBack {
                build: probation.build,
                previous: probation.previous,
                why,
            })
        }
    }
}

/// [`review`]'s bookkeeping: the node's build, probation and the
/// rejection as `facts` find them.
fn follow(facts: &Facts, ladder: &mut Ladder) {
    let hub_moved_on = |rejected: &Rejected| {
        facts
            .outdated
            .as_deref()
            .is_some_and(|hub| hub != rejected.build)
    };
    if ladder.rejected.as_ref().is_some_and(hub_moved_on) {
        ladder.rejected = None;
    }
    let Some(node) = facts.node.as_deref() else {
        return;
    };
    if ladder.node.as_deref() == Some(node) {
        return;
    }
    let previous = ladder.node.replace(node.to_string());
    let on_hubs = facts.outdated.is_none();
    ladder.probation = (on_hubs && previous.is_some()).then(|| Probation {
        build: node.to_string(),
        previous,
        since: facts.now,
    });
}

/// What `runs` (newest first, the hub's record with the runner's mirrored
/// in) say of `probation`.
pub(super) fn judge(probation: &Probation, runs: &[RunRecord]) -> Verdict {
    let mut on = Vec::new();
    let mut before = Vec::new();
    for run in runs.iter().filter(|run| run.by.is_some()) {
        if run.started_at >= probation.since {
            on.push(run);
        } else if !landed(run) {
            before.push(run);
        } else {
            break;
        }
    }
    let known: Vec<String> = before
        .iter()
        .filter_map(|run| trouble_of(run, &before))
        .collect();
    let mut troubles: Vec<String> = Vec::new();
    for run in on.iter().rev() {
        if landed(run) {
            return Verdict::Passed;
        }
        match trouble_of(run, &on) {
            Some(trouble) if !known.contains(&trouble) => troubles.push(trouble),
            Some(_) => troubles.clear(),
            None if run.outcome == RunResult::Failed => troubles.clear(),
            None => {}
        }
        if troubles.len() >= PROBATION_TROUBLES {
            return Verdict::Rejected(rejection(&troubles));
        }
    }
    Verdict::OnProbation
}

/// Why a build whose runs ended in `troubles` in a row is rejected.
fn rejection(troubles: &[String]) -> String {
    let mut named: Vec<&str> = Vec::new();
    for trouble in troubles {
        if !named.contains(&trouble.as_str()) {
            named.push(trouble);
        }
    }
    format!(
        "it landed nothing while {} runs in a row ended in trouble the build before didn't have: {}",
        troubles.len(),
        named.join("; ")
    )
}

/// Whether `run` landed anything.
fn landed(run: &RunRecord) -> bool {
    matches!(run.outcome, RunResult::Landed | RunResult::Partly) || run.landed_entries > 0
}

/// The trouble `run` ended in, as runs compare it, when it looks like the
/// runner's: held for the runner, cut off for stalling, at its time limit
/// or for trouble on its machine, or a failure a run of other branches in
/// `runs` also ended with. `None` for any other end.
fn trouble_of(run: &RunRecord, runs: &[&RunRecord]) -> Option<String> {
    let step = || step_of(&run.steps);
    match (run.outcome, run.cause) {
        (RunResult::Held, RunCause::Runner) => Some("held: the runner can't run the checks".into()),
        (_, RunCause::Stall) => Some(format!("stalled in the {} step", step())),
        (_, RunCause::Timeout) => Some(format!("ran past its time limit in the {} step", step())),
        (RunResult::Interrupted, RunCause::Runner) => {
            Some("stopped for trouble on its machine".into())
        }
        (RunResult::Failed, _) => {
            let cause = normalise_cause(&run.reason);
            let elsewhere = runs.iter().any(|other| {
                other.outcome == RunResult::Failed
                    && !shares_a_branch(run, other)
                    && normalise_cause(&other.reason) == cause
            });
            elsewhere.then(|| format!("failed the same way on other branches: {cause}"))
        }
        _ => None,
    }
}

/// Whether runs `a` and `b` tried an entry of the same branch.
fn shares_a_branch(a: &RunRecord, b: &RunRecord) -> bool {
    a.entries
        .iter()
        .any(|ours| b.entries.iter().any(|theirs| theirs.branch == ours.branch))
}

/// The step a run whose steps were `steps` ended in: the one that failed,
/// else the one it was in, else its last.
fn step_of(steps: &[StageMark]) -> &'static str {
    let failed = steps.iter().rev().find(|mark| mark.passed == Some(false));
    let open = || steps.iter().rev().find(|mark| mark.ended_at.is_none());
    failed
        .or_else(open)
        .or(steps.last())
        .map_or("unknown", |mark| mark.stage.label())
}

#[cfg(test)]
mod tests;
