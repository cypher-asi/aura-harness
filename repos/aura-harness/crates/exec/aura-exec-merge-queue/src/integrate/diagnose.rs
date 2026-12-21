//! Telling a failing test's cause apart: the entry, a flaky test, or a
//! target that is broken already.
//!
//! When the test check fails on an entry's merge, the failing tests are
//! read from its log ([`crate::failure`]) and:
//!
//! 1. the whole test command runs once more on the same merge: passing now, they are flaky, and
//!    the entry goes on (its note names them);
//! 2. else run on the plain target, checked out clean (no untracked file
//!    left over): its own output showing them failing there too, the
//!    target is broken and the entry is not to blame
//!    ([`HoldKind::TargetBroken`], with the target's commits since it
//!    last passed as suspects). A rerun that fails without showing that
//!    (cut off, unable to build, failing other tests) proves nothing:
//!    nothing is held, and the entry's failure stands, saying what the
//!    rerun did and ending with its output (`diagnose/on_target.rs`). Tests
//!    that passed there before, on the same tip, aren't run there again:
//!    each round narrowing down a failed batch would otherwise check out
//!    the target and run them on it once more;
//! 3. else the entry broke them, and fails with their names and output.
//!
//! An entry that fails the same tests on a target tip already found
//! broken parks at once, without running them again.
//!
//! Output that names no tests (not libtest's) fails the entry as before:
//! running a whole unknown suite three times costs more than it tells.
//!
//! A check that isn't a plain `cargo test` or `cargo nextest run` (such
//! as `.aura/queue-check.sh`) can't be rerun by test name on its own
//! command line. It is still diagnosed: step 1 runs it whole, and step 2
//! runs it on the target with [`TIP_ENV`] naming the merge (so it covers
//! what the entry's merge covered) and [`TESTS_ENV`] naming the failing
//! tests (so a script that reads them runs only those; one that doesn't
//! runs whole, which is slower but as right). Before this, a script check
//! was never diagnosed, and every broken target and flaky test was
//! charged to the entry (`docs/merge-queue-reliability.md` §4.2).

mod on_target;

use super::{GitIntegrator, Step, Stop};
use crate::checks::{run_check_in, TESTS_ENV, TIP_ENV};
use crate::config::QueueConfig;
use crate::entry::short_sha;
use crate::failure::{failed_tests, rerun_command, test_excerpt};
use crate::git;
use crate::report::{Hold, HoldKind, Suspect};
use chrono::Utc;
use on_target::{judge, OnTarget};
use std::path::Path;

/// Bytes of a check's log read for its failing tests.
const LOG_BYTES: u64 = 4 * 1024 * 1024;
/// How long entries parked behind a broken target wait at most before
/// they are tried again, should the target never move.
pub(super) const BROKEN_RETRY: chrono::Duration = chrono::Duration::hours(2);
/// Most suspects named when the target's last passing commit is unknown.
const RECENT_SUSPECTS: &str = "5";
/// Lines of a rerun's log on the target kept when it proves nothing, or
/// shows a broken target without a test block to quote: fewer than a
/// run record keeps of an excerpt's end, so its heading stays.
const RERUN_LINES: usize = 25;

impl GitIntegrator {
    /// Diagnose the test check `command` that failed (`stop`) on the
    /// merge in the worktree, onto `target`. `Ok` with a note when the
    /// tests were flaky; else the entry's failure, or a hold when the
    /// target fails them too.
    pub(super) async fn diagnose(
        &self,
        command: &str,
        config: &QueueConfig,
        target: &str,
        stop: Stop,
    ) -> Step<String> {
        let Stop::Fail(mut failure) = stop else {
            return Err(stop);
        };
        let output = read_log(&self.repo.check_log()).await;
        let tests = failed_tests(&output);
        // Named and shown whatever ran them (`.aura/queue-check.sh` too),
        // libtest or nextest; only a cargo command is rerun by test.
        failure.excerpt = test_excerpt(&output, &tests).or(failure.excerpt.take());
        failure.tests.clone_from(&tests);
        if tests.is_empty() {
            return Err(Stop::Fail(failure));
        }
        if let Some(known) = self.known_broken_at(target, &tests) {
            tracing::info!(tests = %tests.join(", "), "The target is known broken at this tip; parking");
            return Err(Stop::Hold(Box::new(known)));
        }
        let worktree = self.repo.worktree();
        let log = self.repo.check_log().with_extension("rerun.log");
        // The whole command again, not only the tests that failed: a pass
        // of just those could hide a test they break in others.
        if run_check_in(
            self.check_jail.as_ref(),
            &worktree,
            (command, config.check_limits()),
            &log,
            &self.check_env(target),
        )
        .await
        .is_ok()
        {
            tracing::warn!(tests = %tests.join(", "), "Flaky tests passed when run again");
            self.facts().flaky.extend(tests.iter().cloned());
            return Ok(format!(
                "flaky, passed when run again: {}",
                tests.join(", ")
            ));
        }
        if self.known_green_at(target, &tests) {
            tracing::info!(tests = %tests.join(", "), "These tests passed on this target tip already; not running them there again");
            return Err(self.merge_broke(target, &tests, failure));
        }
        let rerun = match rerun_command(command, &tests) {
            Some(rerun) => Rerun::Command(rerun),
            None => Rerun::Script(command.to_string()),
        };
        Err(self
            .rerun_on_target(&rerun, config, target, &tests, failure)
            .await)
    }

    /// Run `rerun` (the failing `tests`) on the plain target `target`:
    /// passing there, the entry broke them (`failure`, reworded); failing
    /// there too, the target is broken and the queue holds.
    async fn rerun_on_target(
        &self,
        rerun: &Rerun,
        config: &QueueConfig,
        target: &str,
        tests: &[String],
        failure: Box<crate::report::Failure>,
    ) -> Stop {
        let worktree = self.repo.worktree();
        let log = self.repo.check_log().with_extension("rerun.log");
        let timeout = self.config.git_timeout;
        let mut env = self.check_env(target);
        if let Rerun::Script(_) = rerun {
            match git::run(&worktree, &["rev-parse", "HEAD"], timeout).await {
                Ok(merge) => env.push((TIP_ENV.to_string(), merge.stdout.trim().to_string())),
                Err(error) => return Stop::from(error),
            }
            if names_are_plain(tests) {
                env.push((TESTS_ENV.to_string(), tests.join(" ")));
            }
        }
        let checked_out = self.clean_checkout(target).await;
        if let Err(error) = checked_out {
            return Stop::from(error);
        }
        let ran = run_check_in(
            self.check_jail.as_ref(),
            &worktree,
            (rerun.command(), config.check_limits()),
            &log,
            &env,
        )
        .await;
        let on_target = read_log(&log).await;
        match judge(&ran, &on_target, tests) {
            OnTarget::Passed => {
                self.keep_green(target, tests);
                self.merge_broke(target, tests, failure)
            }
            OnTarget::Confirmed(confirmed) => {
                let hold = self.broken(target, &confirmed, &on_target).await;
                *self
                    .known_broken
                    .lock()
                    .unwrap_or_else(std::sync::PoisonError::into_inner) = Some(hold.clone());
                Stop::Hold(Box::new(hold))
            }
            OnTarget::Unproven(why) => self.unproven(target, tests, failure, &why, &on_target),
        }
    }

    /// Check the plain target `target` out in the worktree, with nothing
    /// untracked left over from the merge or an earlier check: a stray
    /// file (a changelog fragment a test reads from disk) would otherwise
    /// fail the target for what isn't in it.
    pub(super) async fn clean_checkout(
        &self,
        target: &str,
    ) -> Result<(), crate::error::QueueError> {
        let worktree = self.repo.worktree();
        let timeout = self.config.git_timeout;
        let checkout = ["checkout", "--detach", "--force", target];
        git::ok(&worktree, &checkout, timeout).await?;
        git::ok(&worktree, &["clean", "-fd"], timeout).await?;
        Ok(())
    }

    /// The rerun of `tests` on the target at `target` failed for `why`
    /// without showing any of them failing there, printing `output`: no
    /// proof the target is broken, so nothing is held. The merge's
    /// `failure` stands, saying so, its excerpt ending with the rerun's
    /// output so the run's record keeps it.
    fn unproven(
        &self,
        target: &str,
        tests: &[String],
        mut failure: Box<crate::report::Failure>,
        why: &str,
        output: &str,
    ) -> Stop {
        let name = &self.config.target;
        let at = short_sha(target);
        tracing::warn!(tests = %tests.join(", "), %why, "The rerun on the target proves nothing; not holding");
        failure.reason = format!(
            "{} fail on the merge; run again on {name} at {at}, {why}, so {name} isn't shown \
             broken: {}",
            tests.join(", "),
            failure.reason
        );
        let said = format!(
            "The rerun on {name} at {at}: {why}. Its output ended:\n{}",
            last_lines(output, RERUN_LINES)
        );
        failure.excerpt = Some(match failure.excerpt.take() {
            Some(excerpt) => format!("{}\n\n{said}", excerpt.trim_end()),
            None => said,
        });
        Stop::Fail(failure)
    }

    /// The merge broke `tests`, which pass on the target at `target`:
    /// `failure`, reworded to say so.
    fn merge_broke(
        &self,
        target: &str,
        tests: &[String],
        mut failure: Box<crate::report::Failure>,
    ) -> Stop {
        failure.reason = format!(
            "{} fail on the merge and pass on {} at {}: {}",
            tests.join(", "),
            self.config.target,
            short_sha(target),
            failure.reason
        );
        Stop::Fail(failure)
    }

    /// Whether every one of `tests` passed on the target at `target` when
    /// run there again before. A narrowing down of a failed batch runs on
    /// one target tip until something lands, so only its first round
    /// runs them there.
    fn known_green_at(&self, target: &str, tests: &[String]) -> bool {
        let known = self
            .known_green
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        known.as_ref().is_some_and(|(tip, passed)| {
            tip == target && tests.iter().all(|test| passed.contains(test))
        })
    }

    /// Remember that `tests` passed on the target at `target`, with those
    /// already known to pass on the same tip.
    fn keep_green(&self, target: &str, tests: &[String]) {
        let mut known = self
            .known_green
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        let mut passed = match known.take() {
            Some((tip, passed)) if tip == target => passed,
            _ => Vec::new(),
        };
        for test in tests {
            if !passed.contains(test) {
                passed.push(test.clone());
            }
        }
        *known = Some((target.to_string(), passed));
    }

    /// The broken target found before, when it was at `target` and
    /// failed every one of `tests` there.
    fn known_broken_at(&self, target: &str, tests: &[String]) -> Option<Hold> {
        let known = self
            .known_broken
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .clone()?;
        let same_tip = known.target_tip.as_deref() == Some(target);
        let same_tests = tests.iter().all(|test| known.tests.contains(test));
        (same_tip && same_tests).then_some(known)
    }

    /// The hold for a target at `target` that fails `tests`.
    async fn broken(&self, target: &str, tests: &[String], output: &str) -> Hold {
        let now = Utc::now();
        let name = &self.config.target;
        Hold {
            reason: format!(
                "{name} at {} fails {} on its own; the entries that hit it wait until {name} moves",
                short_sha(target),
                tests.join(", ")
            ),
            kind: HoldKind::TargetBroken,
            since: now,
            retry_at: now + BROKEN_RETRY,
            target_tip: Some(target.to_string()),
            tests: tests.to_vec(),
            excerpt: test_excerpt(output, tests)
                .or_else(|| Some(last_lines(output, RERUN_LINES)))
                .filter(|excerpt| !excerpt.trim().is_empty()),
            suspects: self.suspects(target).await,
        }
    }

    /// The target's first-parent commits since it last passed the
    /// checks here, newest first; its last few when that is unknown.
    pub(super) async fn suspects(&self, target: &str) -> Vec<Suspect> {
        let green = self.last_green();
        let range = match &green {
            Some(green) => format!("{green}..{target}"),
            None => target.to_string(),
        };
        let mut args = vec!["log", "--first-parent", "--format=%H%x09%an%x09%s"];
        if green.is_none() {
            args.extend(["-n", RECENT_SUSPECTS]);
        }
        args.push(&range);
        let listed = git::run(&self.repo.top, &args, self.config.git_timeout).await;
        let Ok(listed) = listed else {
            return Vec::new();
        };
        listed
            .stdout
            .lines()
            .filter_map(|line| {
                let mut parts = line.splitn(3, '\t');
                Some(Suspect {
                    sha: parts.next()?.to_string(),
                    author: parts.next()?.to_string(),
                    subject: parts.next().unwrap_or_default().to_string(),
                })
            })
            .take(20)
            .collect()
    }
}

/// How the failing tests are run again on the plain target.
enum Rerun {
    /// A command that runs only them
    Command(String),
    /// The check's own command, told the merge and the tests by
    /// [`TIP_ENV`] and [`TESTS_ENV`]
    Script(String),
}

impl Rerun {
    fn command(&self) -> &str {
        match self {
            Self::Command(command) | Self::Script(command) => command,
        }
    }
}

/// Whether every one of `tests` is a plain test name, safe to pass in a
/// variable a script splits on spaces.
fn names_are_plain(tests: &[String]) -> bool {
    tests.iter().all(|test| {
        test.bytes()
            .all(|b| b.is_ascii_alphanumeric() || b"_:-.".contains(&b))
    })
}

/// The last `count` lines of `text`.
fn last_lines(text: &str, count: usize) -> String {
    let lines: Vec<&str> = text.trim_end().lines().collect();
    let start = lines.len().saturating_sub(count);
    lines.get(start..).unwrap_or_default().join("\n")
}

/// The end of the log at `path` (all of it up to [`LOG_BYTES`]); empty
/// when it can't be read.
pub(super) async fn read_log(path: &Path) -> String {
    use tokio::io::{AsyncReadExt, AsyncSeekExt};
    let Ok(mut file) = tokio::fs::File::open(path).await else {
        return String::new();
    };
    let length = file.metadata().await.map_or(0, |meta| meta.len());
    let start = length.saturating_sub(LOG_BYTES);
    if file.seek(std::io::SeekFrom::Start(start)).await.is_err() {
        return String::new();
    }
    let mut bytes = Vec::new();
    if file.read_to_end(&mut bytes).await.is_err() {
        return String::new();
    }
    String::from_utf8_lossy(&bytes).into_owned()
}
