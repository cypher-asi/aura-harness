//! Running an entry's checks: the ones the target's config file sets,
//! else the inferred ones, in the queue's worktree.

use super::trouble::{Check, Settled};
use super::{GitIntegrator, Step, Stop};
use crate::checks::{run_check_watched, CheckFailure, BASE_ENV, BATCH_ENV};
use crate::config::QueueConfig;
use crate::git;
use crate::live::{CheckWatch, LogTail, Stage};
use crate::report::{Failure, FailureKind};
use std::path::Path;

/// How a check marks a line for the entry's result.
const NOTE_PREFIX: &str = "queue-check: note:";
/// Bytes of a passing check's log read for its notes.
const NOTES_BYTES: u64 = 64 * 1024;
/// What a check its pre-ship check covered says.
const SKIPPED: &str = "passed on this same code in its pre-ship check";
/// The variable a check's build cache is passed in.
pub(super) const TARGET_DIR_ENV: &str = "CARGO_TARGET_DIR";

impl GitIntegrator {
    /// What every check of a merge onto `target` runs with: this
    /// integrator's own variables ([`GitIntegrator::with_check_env`]),
    /// the queue's own build cache as `CARGO_TARGET_DIR` unless those set
    /// one ([`crate::RepoPaths::check_cache`]: never the hub's own, which the
    /// user's builds may hold), the target as [`BASE_ENV`], and
    /// [`BATCH_ENV`] while a batch is tested.
    pub(super) fn check_env(&self, target: &str) -> Vec<(String, String)> {
        let mut env = self.check_env.clone();
        if !env.iter().any(|(name, _)| name == TARGET_DIR_ENV) {
            let cache = self.repo.check_cache().display().to_string();
            env.push((TARGET_DIR_ENV.to_string(), cache));
        }
        env.push((BASE_ENV.to_string(), target.to_string()));
        if self
            .testing_batch
            .load(std::sync::atomic::Ordering::Relaxed)
        {
            env.push((BATCH_ENV.to_string(), "1".to_string()));
        }
        env
    }

    /// Run the checks the target's config file sets (else the inferred
    /// ones) in the worktree for a batch of entries, with [`BATCH_ENV`]
    /// set; says which passed.
    pub(super) async fn check_batch(&self, target: &str) -> Step<String> {
        use std::sync::atomic::Ordering;
        self.testing_batch.store(true, Ordering::Relaxed);
        let checked = self.check(target).await;
        self.testing_batch.store(false, Ordering::Relaxed);
        checked
    }

    /// Run the checks the target's config file sets (else the inferred
    /// ones) in the worktree; says which passed.
    pub(super) async fn check(&self, target: &str) -> Step<String> {
        let worktree = self.repo.worktree();
        let config = self.checks_at(target, &worktree).await?;
        self.note_merge(&worktree).await;
        let log = self.repo.check_log();
        let env = self.check_env(target);
        let tree = self.passed_tree(&worktree).await;
        let mut passed = Vec::new();
        let mut skipped = Vec::new();
        let mut remarks = Vec::new();
        let mut notes = Vec::new();
        for (name, command) in [("build", &config.build), ("test", &config.test)] {
            let Some(command) = command.as_deref() else {
                continue;
            };
            if self.passed_before(name, tree.as_deref(), target, command) {
                skipped.push(name);
                passed.push(name);
                continue;
            }
            let checked = self
                .followed_check(name, (&worktree, &log), (command, &config), &env)
                .await;
            if let Err(failure) = checked {
                let check = Check {
                    name,
                    command,
                    config: &config,
                    target,
                };
                remarks.push(self.after_failure(&check, failure).await?);
            }
            notes.extend(check_notes(&log).await);
            passed.push(name);
        }
        if !skipped.is_empty() {
            let skipped = skipped.join(" and ");
            remarks.push(format!("{skipped} {SKIPPED}, so not run again"));
        }
        Ok(checks_said(&passed, remarks.into_iter().chain(notes)))
    }

    /// What follows `failure` of `check`: the runner's trouble settled
    /// ([`GitIntegrator::settle_trouble`]), then a failed test diagnosed
    /// ([`GitIntegrator::diagnose`]). `Ok` with a note when the check
    /// passes after all (run again on a clean cache, or flaky).
    async fn after_failure(&self, check: &Check<'_>, failure: CheckFailure) -> Step<String> {
        let failure = match self.settle_trouble(check, failure).await? {
            Settled::Passed(note) => return Ok(note),
            Settled::Failed(failure) => failure,
        };
        let stop = check_failed(check.name, &failure);
        // A hung check is not run again: a rerun would only hang too, and
        // one cut off on the target would read as a broken target.
        if check.name != "test" || failure.timed_out {
            return Err(stop);
        }
        self.diagnose(check.command, check.config, check.target, stop)
            .await
    }

    /// Whether check `name`, `command`, already passed on `tree` merged
    /// onto `target`; said on the run's feed when it did.
    fn passed_before(&self, name: &str, tree: Option<&str>, target: &str, command: &str) -> bool {
        let (Some(tree), Some(kept)) = (tree, &self.passed) else {
            return false;
        };
        let covered = kept.covers(tree, target, command);
        if covered {
            let said = format!("{name}: {SKIPPED}");
            self.feed.say(said, crate::live::Tone::Plain);
        }
        covered
    }

    /// The tree checked out in `worktree`, when pre-ship passes may cover
    /// its checks; `None` without passes to look in, or one unread.
    async fn passed_tree(&self, worktree: &Path) -> Option<String> {
        self.passed.as_ref()?;
        let out = git::run(
            worktree,
            &["rev-parse", "HEAD^{tree}"],
            self.config.git_timeout,
        )
        .await
        .ok()?;
        out.ok.then(|| out.stdout.trim().to_string())
    }

    /// Note the commit checked out in `worktree` as the one the run's
    /// checks test, for its record; one that can't be read stays unknown.
    pub(super) async fn note_merge(&self, worktree: &Path) {
        match git::run(worktree, &["rev-parse", "HEAD"], self.config.git_timeout).await {
            Ok(out) if out.ok => self.facts().merge = Some(out.stdout.trim().to_string()),
            Ok(_) => tracing::debug!("The checked commit has no HEAD to read"),
            Err(error) => tracing::debug!(%error, "Could not read the checked commit"),
        }
    }

    /// Run check `name`, `command` of `config`, in `worktree` with its
    /// output in `log` and `env` set, as a step of the run's feed whose
    /// lines it follows ([`crate::live`]).
    pub(super) async fn followed_check(
        &self,
        name: &str,
        (worktree, log): (&Path, &Path),
        (command, config): (&str, &QueueConfig),
        env: &[(String, String)],
    ) -> Result<(), crate::checks::CheckFailure> {
        let stage = if name == "build" {
            Stage::Build
        } else {
            Stage::Test
        };
        self.feed.stage(stage, format!("{name}: {command}"));
        // The last check's log isn't this one's: the follower starts on
        // an empty one. None there is fine too.
        if let Err(error) = tokio::fs::remove_file(log).await {
            tracing::trace!(%error, "No check log to clear");
        }
        let watch = CheckWatch::new(command);
        let tail = LogTail::follow(log.to_path_buf(), self.feed.clone(), watch.clone());
        self.feed.watch(Some(watch.clone()));
        let limits = config.check_limits();
        let jail = self.check_jail.as_ref();
        let checked =
            run_check_watched(worktree, (command, limits), (log, env), Some(&watch), jail).await;
        self.feed.watch(None);
        tail.finish().await;
        checked
    }

    /// The config with the checks of the target commit `target`'s config
    /// file, inferred from `tree` where it sets none.
    pub(super) async fn checks_at(&self, target: &str, tree: &Path) -> Step<QueueConfig> {
        let spec = format!("{target}:{}", crate::config::CONFIG_PATH);
        let shown = git::run(&self.repo.top, &["show", &spec], self.config.git_timeout).await?;
        let text = shown.ok.then_some(shown.stdout);
        let tree = tree.to_path_buf();
        let base = self.config.clone();
        tokio::task::spawn_blocking(move || base.with_checks(text.as_deref(), &tree))
            .await
            .map_err(|e| {
                let why = format!("reading the checks stopped: {e}");
                Stop::Hold(Box::new(super::trouble::runner_hold(why, None, None)))
            })?
            .map_err(Stop::from)
    }
}

/// The checks' result: which `passed`, then each of `notes`.
fn checks_said(passed: &[&str], notes: impl Iterator<Item = String>) -> String {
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

/// What a check says for the entry's result: its `queue-check: note: `
/// lines (a database it couldn't start, say), from the start of its log,
/// where a check prints them before its tests.
pub(super) async fn check_notes(log: &Path) -> Vec<String> {
    use tokio::io::AsyncReadExt;
    let Ok(file) = tokio::fs::File::open(log).await else {
        return Vec::new();
    };
    let mut head = Vec::new();
    if file.take(NOTES_BYTES).read_to_end(&mut head).await.is_err() {
        return Vec::new();
    }
    notes_in(&String::from_utf8_lossy(&head))
}

/// The `queue-check: note: ` lines of `output`, without the prefix.
fn notes_in(output: &str) -> Vec<String> {
    output
        .lines()
        .filter_map(|line| line.trim().strip_prefix(NOTE_PREFIX))
        .map(|note| note.trim().to_string())
        .filter(|note| !note.is_empty())
        .collect()
}

/// The failure of check `name` (`build`, `test`): its reason, and the
/// output after its first line as the excerpt.
pub(super) fn check_failed(name: &str, failure: &crate::checks::CheckFailure) -> Stop {
    let output = failure
        .reason
        .split_once('\n')
        .map_or("", |(_, output)| output);
    Stop::Fail(Box::new(Failure {
        excerpt: (!output.trim().is_empty()).then(|| output.to_string()),
        ..Failure::new(
            FailureKind::Check,
            format!("{name} `{}` {}", failure.command, failure.reason),
        )
    }))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_checks_notes_are_its_marked_lines() {
        let output = "queue-check: harness: cargo test\n\
                      queue-check: note: postgres: no Docker or podman here; aura-db's live tests skipped\n\
                      running 3 tests\nqueue-check: note:   \n";
        assert_eq!(
            notes_in(output),
            ["postgres: no Docker or podman here; aura-db's live tests skipped"]
        );
        assert!(notes_in("test result: ok").is_empty());
    }
}
