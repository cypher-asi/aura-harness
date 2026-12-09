//! Checks that already passed on a tree. A runner's pre-ship check that
//! passed on the very code its queue then tests lets the queue land it
//! without running the same check on the same code again
//! (`docs/merge-queue-runner.md` §7, "Pre-ship check").
//!
//! ## Invariants
//!
//! - A check is skipped only for the same tree merged onto the same
//!   target commit (the check picks what it covers by that commit, as
//!   [`super::BASE_ENV`]), and only for a command that ran there: the same
//!   command, or one step of a plain `a && b` chain that passed as a whole.
//! - Memory only, and only the newest [`KEPT`]: a runner that restarted
//!   runs every check again.

use std::collections::VecDeque;
use std::sync::Mutex;

/// How many passes are remembered.
const KEPT: usize = 64;

/// The checks that passed lately, by tree and target commit.
#[derive(Debug, Default)]
pub struct PassedChecks {
    kept: Mutex<VecDeque<Passed>>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
struct Passed {
    tree: String,
    base: String,
    command: String,
}

impl PassedChecks {
    /// Remember that `command` passed on `tree` merged onto the target
    /// commit `base`.
    pub fn record(&self, tree: &str, base: &str, command: &str) {
        let passed = Passed {
            tree: tree.to_string(),
            base: base.to_string(),
            command: command.to_string(),
        };
        let mut kept = self.kept();
        kept.retain(|old| *old != passed);
        kept.push_back(passed);
        while kept.len() > KEPT {
            kept.pop_front();
        }
    }

    /// Whether `command` already passed on `tree` merged onto `base`.
    #[must_use]
    pub fn covers(&self, tree: &str, base: &str, command: &str) -> bool {
        self.kept().iter().any(|passed| {
            passed.tree == tree && passed.base == base && ran_in(&passed.command, command)
        })
    }

    fn kept(&self) -> std::sync::MutexGuard<'_, VecDeque<Passed>> {
        self.kept
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
    }
}

/// Whether `command` ran and passed when `passed` did: it is `passed`, or
/// one step of `passed` as a plain `&&` chain. With `||`, `;`, a pipe, a
/// lone `&` or a newline in it, a step may fail while the whole passes.
fn ran_in(passed: &str, command: &str) -> bool {
    let command = command.trim();
    if passed.trim() == command {
        return true;
    }
    if passed.replace("&&", "").contains(['|', ';', '&', '\n']) {
        return false;
    }
    passed.split("&&").any(|step| step.trim() == command)
}

#[cfg(test)]
mod tests {
    use super::*;

    const BUILD: &str = "bash .aura/queue-check.sh build";
    const TEST: &str = "bash .aura/queue-check.sh test";

    #[test]
    fn a_pass_covers_its_own_tree_and_base_only() {
        let passed = PassedChecks::default();
        passed.record("t1", "b1", TEST);
        assert!(passed.covers("t1", "b1", TEST));
        assert!(!passed.covers("t2", "b1", TEST), "another tree");
        assert!(!passed.covers("t1", "b2", TEST), "another target commit");
        assert!(!passed.covers("t1", "b1", BUILD), "another command");
    }

    #[test]
    fn each_step_of_a_passing_chain_passed() {
        let passed = PassedChecks::default();
        passed.record("t", "b", &format!("{BUILD} && {TEST}"));
        assert!(passed.covers("t", "b", BUILD));
        assert!(passed.covers("t", "b", TEST));
        assert!(!passed.covers("t", "b", "bash .aura/queue-check.sh"));
    }

    #[test]
    fn a_chain_a_step_may_fail_in_covers_no_step() {
        for chain in [
            format!("{BUILD} || true && {TEST}"),
            format!("{BUILD}; {TEST}"),
            format!("{BUILD} | tee log && {TEST}"),
            format!("{BUILD} & {TEST}"),
            format!("{BUILD}\n{TEST}"),
        ] {
            let passed = PassedChecks::default();
            passed.record("t", "b", &chain);
            assert!(!passed.covers("t", "b", BUILD), "{chain}");
            assert!(!passed.covers("t", "b", TEST), "{chain}");
        }
    }

    #[test]
    fn only_the_newest_passes_are_kept() {
        let passed = PassedChecks::default();
        for n in 0..=KEPT {
            passed.record(&format!("t{n}"), "b", TEST);
        }
        assert!(!passed.covers("t0", "b", TEST));
        assert!(passed.covers("t1", "b", TEST));
        assert!(passed.covers(&format!("t{KEPT}"), "b", TEST));
    }
}
