//! Checking a pipeline: a chain of several batches ([`crate::batch`],
//! "Pipelines"), every batch's tip checked at once, each on a check
//! worker of its own.
//!
//! - Worker 0 is the queue's own worktree, with its build cache, its
//!   feed and the whole diagnosis of a failing test (flaky, broken
//!   target), exactly as a batch on its own is checked.
//! - Worker `k` (1 and up) is a worktree of its own in the work folder
//!   ([`crate::RepoPaths::worker`]) with a build cache of its own, checked
//!   quietly. A failure there isn't diagnosed: it only stops the landing
//!   at the batch before it, and the next run checks that batch again,
//!   on worker 0.
//!
//! ## Invariants
//!
//! - What lands is the tip of the longest run of passing batches from
//!   the front, in one move ([`GitIntegrator::land_chain`]), and that tip
//!   was checked: the target never points at an unchecked commit.
//! - Nothing after the first batch that didn't pass lands, whatever its
//!   own checks said: they ran on top of it.
//! - The worktrees are made one after the other, before any check
//!   starts; only the checks run at once.
//! - A worker's checks stop when the pipeline does: dropping a check
//!   kills its process group ([`crate::checks`]).

use super::batch::Link;
use super::checking::{check_failed, check_notes, TARGET_DIR_ENV};
use super::diagnose::read_log;
use super::{GitIntegrator, Step, Stop};
use crate::batch::BatchOutcome;
use crate::checks::{run_check_in, CheckLimits, BATCH_ENV};
use crate::config::QueueConfig;
use crate::entry::short_sha;
use crate::forge::Forge;
use crate::live::Tone;
use crate::report::Failure;
use std::path::PathBuf;

/// How one batch's checks went.
pub(super) enum Checked {
    /// Every check passed; what they said
    Passed(String),
    /// A check failed
    Failed(Box<Failure>),
    /// Not judged: its worker couldn't be made, or stopped
    Untested,
}

/// A worker's checks, run in a task of their own; stopped when dropped.
pub(super) struct Job(tokio::task::JoinHandle<Checked>);

impl Drop for Job {
    fn drop(&mut self) {
        self.0.abort();
    }
}

/// What a worker other than 0 runs: owned, so it runs in a task.
struct WorkerChecks {
    tree: PathBuf,
    log: PathBuf,
    env: Vec<(String, String)>,
    checks: Vec<(&'static str, String)>,
    limits: CheckLimits,
    jail: Option<crate::checks::CheckJail>,
}

impl GitIntegrator {
    /// Check `chain`, built on `target`, as batches of `segment` at once,
    /// and land the passing ones from the front.
    pub(super) async fn check_pipeline(
        &self,
        forge: Option<&dyn Forge>,
        chain: &[Link],
        segment: usize,
        target: &str,
    ) -> Step<BatchOutcome> {
        let ends = segment_ends(chain.len(), segment);
        let tips: Vec<&str> = ends.iter().map(|end| tip(chain, *end)).collect();
        tracing::info!(entries = chain.len(), batches = ends.len(), target = %short_sha(target), "Testing a pipeline of batches");
        let said = format!("checking {} batches side by side", ends.len());
        self.feed.say(said, Tone::Plain);
        let config = self.checks_at(target, &self.repo.worktree()).await?;
        let jobs = self.start_workers(&tips[1..], target, &config).await;
        self.prepare_tree(&self.repo.worktree(), tips[0]).await?;
        let first = match self.check_batch(target).await {
            Ok(checked) => Checked::Passed(checked),
            Err(Stop::Fail(failure)) => Checked::Failed(failure),
            Err(other) => return Err(other),
        };
        let mut results = vec![first];
        if matches!(results[0], Checked::Passed(_)) {
            results.extend(finish(jobs).await);
        }
        self.land_passing(forge, chain, &ends, results, target)
            .await
    }

    /// Make a worker for each of `tips`, one after the other, and start
    /// its checks. A worker that can't be made ends the pipeline there.
    pub(super) async fn start_workers(
        &self,
        tips: &[&str],
        target: &str,
        config: &QueueConfig,
    ) -> Vec<Job> {
        let mut jobs = Vec::with_capacity(tips.len());
        for (index, at) in tips.iter().enumerate() {
            let k = index + 1;
            let tree = self.repo.worker(k);
            if let Err(stop) = self.prepare_tree(&tree, at).await {
                let why = match stop {
                    Stop::Fail(failure) => failure.reason,
                    Stop::Hold(hold) => hold.reason,
                    Stop::Moved => "the target moved".to_string(),
                };
                tracing::warn!(worker = k, %why, "A check worker could not be made; the pipeline ends before it");
                break;
            }
            let checks = WorkerChecks {
                tree,
                log: self.repo.worker_log(k),
                env: self.worker_env(k, target),
                checks: commands(config),
                limits: config.check_limits(),
                jail: self.check_jail.clone(),
            };
            jobs.push(Job(tokio::spawn(checks.run())));
        }
        jobs
    }

    /// What worker `k`'s checks run with: what worker 0's do, a build
    /// cache of its own, and [`BATCH_ENV`] (every test, not fail-fast).
    fn worker_env(&self, k: usize, target: &str) -> Vec<(String, String)> {
        let mut env: Vec<(String, String)> = self
            .check_env(target)
            .into_iter()
            .filter(|(name, _)| name != BATCH_ENV)
            .collect();
        for (name, value) in &mut env {
            if name == TARGET_DIR_ENV {
                *value = format!("{value}-worker-{k}");
            }
        }
        env.push((BATCH_ENV.to_string(), "1".to_string()));
        env
    }

    /// Land the batches of `chain` (ending at `ends`) that passed, from
    /// the front, as one move to the last one's tip; say what failed.
    async fn land_passing(
        &self,
        forge: Option<&dyn Forge>,
        chain: &[Link],
        ends: &[usize],
        results: Vec<Checked>,
        target: &str,
    ) -> Step<BatchOutcome> {
        let Verdict { passed, failed } = passing(ends, results);
        let Some((end, checked)) = passed else {
            return Ok(match failed {
                Some((tried, failure)) => BatchOutcome::Failed {
                    tried,
                    failure: *failure,
                },
                None => BatchOutcome::Single,
            });
        };
        let chain = chain.get(..end).unwrap_or(chain);
        let landed = self.land_chain(forge, chain, target, &checked).await?;
        Ok(match (landed, failed) {
            (BatchOutcome::Landed(done), Some((tried, failure))) if !done.is_empty() => {
                BatchOutcome::Partly {
                    landed: done,
                    tried,
                    failure: *failure,
                }
            }
            (outcome, _) => outcome,
        })
    }
}

impl WorkerChecks {
    /// Run the checks one after the other; the first that fails ends it.
    async fn run(self) -> Checked {
        let mut passed = Vec::new();
        let mut notes = Vec::new();
        for (name, command) in &self.checks {
            if let Err(error) = tokio::fs::remove_file(&self.log).await {
                tracing::trace!(%error, "No worker check log to clear");
            }
            let jail = self.jail.as_ref();
            let ran = run_check_in(
                jail,
                &self.tree,
                (command, self.limits),
                &self.log,
                &self.env,
            )
            .await;
            if let Err(failure) = ran {
                let Stop::Fail(mut failure) = check_failed(name, &failure) else {
                    return Checked::Untested;
                };
                failure.tests = crate::failure::failed_tests(&read_log(&self.log).await);
                return Checked::Failed(failure);
            }
            notes.extend(check_notes(&self.log).await);
            passed.push(*name);
        }
        Checked::Passed(passed_note(&passed, &notes))
    }
}

/// Wait for `jobs` in order, up to the first that didn't pass; the ones
/// after it are stopped, unread.
pub(super) async fn finish(jobs: Vec<Job>) -> Vec<Checked> {
    let mut results = Vec::with_capacity(jobs.len());
    for mut job in jobs {
        let checked = (&mut job.0).await.unwrap_or(Checked::Untested);
        let passed = matches!(checked, Checked::Passed(_));
        results.push(checked);
        if !passed {
            break;
        }
    }
    results
}

/// Wait for every one of `jobs`, in order.
pub(super) async fn wait_all(jobs: Vec<Job>) -> Vec<Checked> {
    let mut results = Vec::with_capacity(jobs.len());
    for mut job in jobs {
        results.push((&mut job.0).await.unwrap_or(Checked::Untested));
    }
    results
}

/// What a pipeline's checks decide.
struct Verdict {
    /// The end of the last batch in the run of passing ones from the
    /// front, with what its checks said
    passed: Option<(usize, String)>,
    /// The size and failure of the batch that failed right after that
    /// run, if one did
    failed: Option<(usize, Box<Failure>)>,
}

/// The [`Verdict`] of the batches ending at `ends`, checked as `results`.
fn passing(ends: &[usize], results: Vec<Checked>) -> Verdict {
    let mut passed = None;
    let mut start = 0;
    for (end, result) in ends.iter().zip(results) {
        match result {
            Checked::Passed(said) => passed = Some((*end, said)),
            Checked::Failed(failure) => {
                let failed = Some((end - start, failure));
                return Verdict { passed, failed };
            }
            Checked::Untested => break,
        }
        start = *end;
    }
    Verdict {
        passed,
        failed: None,
    }
}

/// Where each batch of a chain of `len` ends (exclusive), in batches of
/// `segment`; the last may be shorter.
fn segment_ends(len: usize, segment: usize) -> Vec<usize> {
    let segment = segment.max(1);
    (1..=len.div_ceil(segment))
        .map(|batch| (batch * segment).min(len))
        .collect()
}

/// The merge commit the batch ending at `end` ends with.
fn tip(chain: &[Link], end: usize) -> &str {
    chain
        .get(end.saturating_sub(1))
        .map_or("", |link| link.merged.as_str())
}

/// The checks `config` runs, in order.
fn commands(config: &QueueConfig) -> Vec<(&'static str, String)> {
    [("build", &config.build), ("test", &config.test)]
        .into_iter()
        .filter_map(|(name, command)| command.clone().map(|command| (name, command)))
        .collect()
}

/// What the checks that `passed` say, with their `notes`.
fn passed_note(passed: &[&str], notes: &[String]) -> String {
    let mut said = if passed.is_empty() {
        "no build or test configured".to_string()
    } else {
        format!("{} passed", passed.join(" and "))
    };
    for note in notes {
        said.push_str(&format!("; {note}"));
    }
    said
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_chain_is_cut_into_batches_the_last_one_shorter() {
        assert_eq!(segment_ends(8, 4), [4, 8]);
        assert_eq!(segment_ends(7, 3), [3, 6, 7]);
        assert_eq!(segment_ends(3, 1), [1, 2, 3]);
        assert_eq!(segment_ends(2, 0), [1, 2]);
    }

    fn failed() -> Checked {
        Checked::Failed(Box::new(Failure::new(
            crate::report::FailureKind::Check,
            "test failed",
        )))
    }

    fn ok(said: &str) -> Checked {
        Checked::Passed(said.to_string())
    }

    fn decided(ends: &[usize], results: Vec<Checked>) -> (Option<(usize, String)>, Option<usize>) {
        let verdict = passing(ends, results);
        (verdict.passed, verdict.failed.map(|(tried, _)| tried))
    }

    #[test]
    fn the_passing_batches_from_the_front_land_and_the_first_failure_is_named() {
        let a = Some((2, "a".to_string()));
        assert_eq!(
            decided(&[2, 4, 6], vec![ok("a"), failed(), ok("c")]),
            (a, Some(2))
        );
        let b = Some((4, "b".to_string()));
        assert_eq!(
            decided(&[2, 4, 5], vec![ok("a"), ok("b"), failed()]),
            (b, Some(1))
        );
        assert_eq!(decided(&[3, 6], vec![failed()]), (None, Some(3)));
    }

    #[test]
    fn an_untested_batch_ends_the_landing_without_blaming_anyone() {
        let results = vec![ok("a"), Checked::Untested, ok("c")];
        assert_eq!(
            decided(&[2, 4, 6], results),
            (Some((2, "a".to_string())), None)
        );
    }
}
