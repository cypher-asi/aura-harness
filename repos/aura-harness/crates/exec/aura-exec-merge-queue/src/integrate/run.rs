//! One entry's run, reported into the integrator's feed as it goes
//! ([`crate::live`]): its merge step starts each attempt, the checks and
//! the landing say their own steps, and how it ended closes the run.

use super::remote::Gone;
use super::{GitIntegrator, Stop, LAND_ATTEMPTS};
use crate::entry::MergeEntry;
use crate::live::{Stage, Tone};
use crate::state::RunOutcome;

impl GitIntegrator {
    /// Land `entry`, reporting the run into the feed.
    pub(super) async fn run_reported(&self, entry: &MergeEntry) -> RunOutcome {
        self.feed.begin(std::slice::from_ref(entry));
        let outcome = self.run(entry).await;
        self.report_end(&outcome);
        outcome
    }

    /// The last line of a run and its end: landed, failed, or waiting.
    pub(super) fn report_end(&self, outcome: &RunOutcome) {
        let first = |text: &str| text.lines().next().unwrap_or_default().to_string();
        match outcome {
            RunOutcome::Merged { note, .. } => {
                self.feed
                    .say(format!("landed: {}", first(note)), Tone::Good);
            }
            RunOutcome::Failed(failure) => {
                self.feed
                    .say(format!("failed: {}", first(&failure.reason)), Tone::Bad);
            }
            RunOutcome::Held(hold) => {
                self.feed
                    .say(format!("waits: {}", first(&hold.reason)), Tone::Plain);
            }
            RunOutcome::Requeued(why) => {
                self.feed
                    .say(format!("queued again: {}", first(why)), Tone::Plain);
            }
        }
        self.feed.end(matches!(outcome, RunOutcome::Merged { .. }));
    }

    async fn run(&self, entry: &MergeEntry) -> RunOutcome {
        // An entry whose branch is gone and whose commit is on the target
        // already (it landed, and a copy of it was queued again) is merged:
        // there is nothing to fetch, test or blame it for. A branch that
        // still exists takes the usual path, which also closes its PR.
        match self.landed_and_gone(entry).await {
            Some(Gone::OnTarget(tip)) => {
                let merged = self.landing_of(&entry.head, &tip).await;
                return RunOutcome::Merged {
                    merged: merged.unwrap_or(tip),
                    note: format!(
                        "{} is on {} already; nothing to merge",
                        entry.short_head(),
                        self.config.target
                    ),
                    pr: entry.pr.clone(),
                };
            }
            Some(Gone::Merged(outcome)) => return outcome,
            None => {}
        }
        for _ in 0..LAND_ATTEMPTS {
            let target = &self.config.target;
            self.feed.stage(
                Stage::Merge,
                format!("fetching {} and merging it with {target}", entry.branch),
            );
            match self.attempt(entry).await {
                Ok(outcome) => {
                    if let RunOutcome::Merged { merged, .. } = &outcome {
                        *self
                            .last_green
                            .lock()
                            .unwrap_or_else(std::sync::PoisonError::into_inner) =
                            Some(merged.clone());
                    }
                    return outcome;
                }
                Err(Stop::Fail(failure)) => return RunOutcome::Failed(*failure),
                Err(Stop::Hold(hold)) => return RunOutcome::Held(*hold),
                Err(Stop::Moved) => {
                    tracing::info!(entry = %entry.id, "Target moved while checking; trying again");
                    self.feed
                        .say(format!("{target} moved while checking; again"), Tone::Plain);
                }
            }
        }
        // Nobody's fault, least of all the entry's: pushes from outside
        // the queue kept moving the target. It goes back to its place.
        RunOutcome::Requeued(format!(
            "{} or the branch moved under each of {LAND_ATTEMPTS} tries (pushes from outside the \
             queue); queued again",
            self.config.target
        ))
    }
}
