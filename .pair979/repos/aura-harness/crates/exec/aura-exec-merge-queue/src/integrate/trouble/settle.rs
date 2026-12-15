//! Settling a check that failed the way a runner does: once more on a
//! clean incremental cache, then on the plain target, which decides
//! whose trouble it is.

use super::{check_symptom, runner_hold};
use crate::checks::jail::FRESH_ENV;
use crate::checks::{run_check_in, CheckFailure, TIP_ENV};
use crate::config::QueueConfig;
use crate::entry::short_sha;
use crate::git;
use crate::integrate::checking::TARGET_DIR_ENV;
use crate::integrate::{GitIntegrator, Step, Stop};
use crate::live::Tone;
use crate::report::{Failure, FailureKind};
use std::path::{Path, PathBuf};

/// The folder of a build cache that holds its incremental state.
const INCREMENTAL: &str = "incremental";

/// How a failed check settled without a decision of its own.
#[derive(Debug)]
pub(crate) enum Settled {
    /// It passed when run again; the note says so
    Passed(String),
    /// It failed as the check's own verdict: the usual path takes it
    Failed(CheckFailure),
}

/// What a settled check ran.
pub(crate) struct Check<'a> {
    /// `build` or `test`
    pub(crate) name: &'a str,
    pub(crate) command: &'a str,
    pub(crate) config: &'a QueueConfig,
    /// The target's tip the merge is onto
    pub(crate) target: &'a str,
}

impl GitIntegrator {
    /// Settle `failure` of `check` on the merge in the worktree. Not a
    /// runner's symptom: [`Settled::Failed`] as it is. Else it runs again
    /// on a clean incremental cache: passing, [`Settled::Passed`]; failing
    /// without a symptom, [`Settled::Failed`]. Failing with one again, the
    /// check runs on the plain target: failing there too, the queue holds
    /// ([`crate::HoldKind::Runner`]); passing there, the entry fails.
    pub(in crate::integrate) async fn settle_trouble(
        &self,
        check: &Check<'_>,
        failure: CheckFailure,
    ) -> Step<Settled> {
        let Some(symptom) = check_symptom(&failure) else {
            return Ok(Settled::Failed(failure));
        };
        let name = check.name;
        tracing::warn!(check = name, %symptom, "A check failed the way a runner does; again on a clean cache");
        self.feed.say(
            format!(
                "{name} looks like the runner's trouble ({symptom}); again on a clean build cache"
            ),
            Tone::Plain,
        );
        self.clear_incremental(check.target).await;
        let worktree = self.repo.worktree();
        let log = self.repo.check_log();
        let mut env = self.check_env(check.target);
        if self.check_jail.is_some() {
            // The jail's cache is the build user's: its prepare step
            // clears it, as the node can't.
            env.push((FRESH_ENV.to_string(), "1".to_string()));
        }
        let again = run_check_in(
            self.check_jail.as_ref(),
            &worktree,
            (check.command, check.config.check_limits()),
            &log,
            &env,
        )
        .await;
        let again = match again {
            Ok(()) => {
                return Ok(Settled::Passed(format!(
                    "{name} passed when run again on a clean build cache ({symptom})"
                )))
            }
            Err(again) => again,
        };
        let Some(symptom) = check_symptom(&again) else {
            return Ok(Settled::Failed(again));
        };
        Err(self.on_plain_target(check, &symptom, again).await)
    }

    /// Run `check` on the plain target, over what the merge in the
    /// worktree picked ([`TIP_ENV`]), after it failed on the merge with
    /// `symptom` twice (`failure`): failing there too, the runner holds;
    /// passing there, the entry broke it.
    async fn on_plain_target(
        &self,
        check: &Check<'_>,
        symptom: &str,
        failure: CheckFailure,
    ) -> Stop {
        let worktree = self.repo.worktree();
        let timeout = self.config.git_timeout;
        let merge = match git::ok(&worktree, &["rev-parse", "HEAD"], timeout).await {
            Ok(merge) => merge,
            Err(error) => return Stop::from(error),
        };
        let checkout = ["checkout", "--detach", "--force", check.target];
        if let Err(error) = git::ok(&worktree, &checkout, timeout).await {
            return Stop::from(error);
        }
        let mut env = self.check_env(check.target);
        env.push((TIP_ENV.to_string(), merge));
        let log = self.repo.check_log().with_extension("target.log");
        let target_name = &self.config.target;
        let at = short_sha(check.target);
        let name = check.name;
        let on_target = run_check_in(
            self.check_jail.as_ref(),
            &worktree,
            (check.command, check.config.check_limits()),
            &log,
            &env,
        )
        .await;
        match on_target {
            Ok(()) => Stop::Fail(Box::new(Failure {
                excerpt: Some(failure.reason.clone()),
                ..Failure::new(
                    FailureKind::Check,
                    format!(
                        "{name} `{}` fails on the merge ({symptom}) and passes on {target_name} at {at}: {}",
                        failure.command, failure.reason
                    ),
                )
            })),
            Err(there) => Stop::Hold(Box::new(runner_hold(
                format!(
                    "the runner can't run {name} `{}` ({symptom}): it fails on {target_name} at {at} too, \
                     after a retry on a clean build cache",
                    check.command
                ),
                Some(check.target.to_string()),
                Some(there.reason),
            ))),
        }
    }

    /// Remove the incremental build state of the checks' build cache
    /// (`CARGO_TARGET_DIR`): stale state is what leaves a linker with an
    /// undefined hidden symbol. What can't be removed is logged.
    async fn clear_incremental(&self, target: &str) {
        let env = self.check_env(target);
        let Some((_, cache)) = env.iter().find(|(name, _)| name == TARGET_DIR_ENV) else {
            return;
        };
        let cache = PathBuf::from(cache);
        let cleared = tokio::task::spawn_blocking(move || remove_incremental(&cache)).await;
        if let Err(error) = cleared {
            tracing::warn!(%error, "Could not clear the checks' incremental build state");
        }
    }
}

/// Remove each `incremental` folder one or two levels under `cache`
/// (`<profile>/incremental`, `<triple>/<profile>/incremental`).
fn remove_incremental(cache: &Path) {
    for level in children(cache) {
        remove_logged(&level.join(INCREMENTAL));
        for deeper in children(&level) {
            remove_logged(&deeper.join(INCREMENTAL));
        }
    }
}

/// The folders in `dir`; none when it can't be read.
fn children(dir: &Path) -> Vec<PathBuf> {
    let Ok(read) = std::fs::read_dir(dir) else {
        return Vec::new();
    };
    read.filter_map(Result::ok)
        .map(|entry| entry.path())
        .filter(|path| path.is_dir() && path.file_name().is_some_and(|name| name != INCREMENTAL))
        .collect()
}

/// Remove `folder` when it is there, logging what fails.
fn remove_logged(folder: &Path) {
    if !folder.is_dir() {
        return;
    }
    if let Err(error) = std::fs::remove_dir_all(folder) {
        tracing::warn!(path = %folder.display(), %error, "Could not remove incremental build state");
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_incremental_state_is_removed_from_the_cache() {
        let cache = tempfile::tempdir().unwrap();
        let root = cache.path();
        for dir in [
            "debug/incremental/a",
            "debug/deps",
            "x86_64-unknown-linux-gnu/release/incremental/b",
            "x86_64-unknown-linux-gnu/release/build",
        ] {
            std::fs::create_dir_all(root.join(dir)).unwrap();
        }
        remove_incremental(root);
        assert!(!root.join("debug/incremental").exists());
        assert!(!root
            .join("x86_64-unknown-linux-gnu/release/incremental")
            .exists());
        assert!(root.join("debug/deps").is_dir(), "the build stays");
        assert!(root.join("x86_64-unknown-linux-gnu/release/build").is_dir());
    }
}
