//! Batches: several waiting entries tested as one combined merge, when a
//! repo's config asks for them (`batch` above 1). By default every entry
//! is built, tested and landed on its own, one at a time.
//!
//! The integrator builds a chain on the target's tip `T`, each link a
//! merge commit as a single landing makes one (`Mi = merge(M(i-1), ei)`),
//! runs the checks once on the chain's tip, and on a pass moves the target
//! from `T` straight to that tip. See `docs/merge-queue-runner.md` §7.
//!
//! ## Invariants
//!
//! - Only a tested chain tip lands, and the target goes from `T` to it in
//!   one move: it never points at an untested link.
//! - A failed batch fails no entry and tells no PR: only an entry that
//!   fails on its own is failed and reported, so a culprit is always
//!   found by a single run, exactly as without batches.
//! - [`Planner`] only chooses how many entries to try next. Every choice
//!   is safe; a wrong one costs a test run, never correctness.
//!
//! ## Pipelines
//!
//! With `pipeline` above 1, the chain holds up to `pipeline` batches one
//! after another, and every batch's tip is checked at once, each on a
//! check worker of its own (`integrate::pipeline`). A later batch's tip
//! holds every batch before it, so the longest run of passing batches
//! from the front lands in one move to its last tip, which was tested.
//! What comes after the first failing batch was tested on top of it, so
//! its results are thrown away and it goes back, uncharged.

use crate::entry::EntryId;
use crate::report::{Failure, Hold};
use crate::state::RunOutcome;

/// Largest batch, whatever the config says. More throughput comes from
/// more batches at once (`pipeline`), not larger ones: a larger batch
/// makes every bisection longer, and the planner's halving starts here.
pub const MAX_BATCH: usize = 8;
/// Batch size when the config sets none: one entry at a time, so each
/// merge's own checks pass before it lands.
pub const DEFAULT_BATCH: usize = 1;
/// Most batches checked at once, whatever the config says: each needs a
/// check worker of its own, with its own worktree and build cache.
pub const MAX_PIPELINE: usize = 8;
/// Batches checked at once when the config sets none: one.
pub const DEFAULT_PIPELINE: usize = 1;

/// The batch size a config's `batch` value asks for: `None` is the
/// default, and anything else is kept between 1 (no batches) and
/// [`MAX_BATCH`].
#[must_use]
pub fn batch_size(set: Option<usize>) -> usize {
    set.unwrap_or(DEFAULT_BATCH).clamp(1, MAX_BATCH)
}

/// The pipeline depth a config's `pipeline` value asks for: `None` is the
/// default, and anything else is kept between 1 (one batch at a time) and
/// [`MAX_PIPELINE`].
#[must_use]
pub fn pipeline_depth(set: Option<usize>) -> usize {
    set.unwrap_or(DEFAULT_PIPELINE).clamp(1, MAX_PIPELINE)
}

/// How a batch run ended.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum BatchOutcome {
    /// The first `outcomes.len()` entries landed together at the tested
    /// tip, one [`RunOutcome::Merged`] each, in order. The others weren't
    /// tried: they go back to their places.
    Landed(Vec<RunOutcome>),
    /// The combination of the first `tried` entries failed its checks
    /// (not flaky, not the target's fault). Nothing landed.
    Failed {
        /// How many entries the failing combination held
        tried: usize,
        /// Why it failed
        failure: Failure,
    },
    /// A pipeline's first batches landed, one [`RunOutcome::Merged`] each
    /// in order, and the `tried` entries right after them failed their
    /// checks together. The entries after those weren't judged: their
    /// checks ran on top of the failing ones. All but the landed go back.
    Partly {
        /// The entries that landed, from the front
        landed: Vec<RunOutcome>,
        /// How many entries the failing batch after them held
        tried: usize,
        /// Why it failed
        failure: Failure,
    },
    /// Not the entries' fault: they go back, uncharged, and the queue
    /// holds as the hold says.
    Held(Hold),
    /// Some entries need no run: each landed outside the queue (a push
    /// to the target it didn't make, a PR merged by hand) or lost its
    /// branch, and ends as its [`RunOutcome`] says. Nothing was tested;
    /// the others go back and are batched again at once.
    Settled(Vec<(EntryId, RunOutcome)>),
    /// The target (or a PR) moved under every try, by pushes from
    /// outside the queue. Nothing landed and nobody is at fault: the
    /// entries go back and are batched again.
    Moved,
    /// No combination of two or more could be built or landed (a
    /// conflict, a batch size of one). Nothing landed; the first entry
    /// runs on its own next.
    Single,
}

/// Chooses how many entries the next run tries, from what the last runs
/// found (`docs/merge-queue-runner.md` §7, "Bisection").
///
/// It keeps the shortest prefix of the waiting entries known to fail on
/// the current target, and an adaptive size that halves on every failed
/// run and grows by one on every pass, so a run of failures soon falls
/// back to one entry at a time.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Planner {
    /// Shortest prefix known to fail
    failing: Option<usize>,
    /// Size to try while no prefix is known to fail
    size: usize,
    /// The next run is of one entry
    single: bool,
    /// Runs so far narrowing down the failure `failing` names
    round: u32,
    /// Runs in a row that ended with the target moved under them
    moved: u32,
}

/// Runs in a row that may end with the target moved under them before
/// the queue stops taking it for outside pushes ([`Planner::moved`]).
pub const MOVED_RUNS: u32 = 3;

impl Default for Planner {
    fn default() -> Self {
        Self {
            failing: None,
            size: MAX_BATCH,
            single: false,
            round: 0,
            moved: 0,
        }
    }
}

impl Planner {
    /// How many entries to try next, with batches of at most `limit`.
    #[must_use]
    pub fn next(&self, limit: usize) -> usize {
        let limit = limit.clamp(1, MAX_BATCH);
        if self.single {
            return 1;
        }
        match self.failing {
            Some(failing) => (failing / 2).clamp(1, limit),
            None => self.size.min(limit),
        }
    }

    /// The first `count` entries landed (alone, or as a batch).
    pub fn landed(&mut self, count: usize) {
        self.single = false;
        self.moved = 0;
        self.failing = self
            .failing
            .and_then(|failing| failing.checked_sub(count))
            .filter(|left| *left > 0);
        self.size = (self.size + 1).min(MAX_BATCH);
    }

    /// The combination of the first `tried` entries failed.
    pub fn failed(&mut self, tried: usize) {
        if self.failing.is_none() {
            self.round = 0;
        }
        self.single = false;
        self.moved = 0;
        self.failing = Some(tried.max(1));
        self.size = (self.size / 2).max(1);
    }

    /// An entry run on its own failed: it is out of the queue, and what
    /// was known about the prefix with it no longer holds.
    pub fn single_failed(&mut self) {
        self.single = false;
        self.moved = 0;
        self.failing = None;
        self.size = (self.size / 2).max(1);
    }

    /// A run ended with the target moved under every try of it, and its
    /// entries went back. Returns whether that kept happening
    /// ([`MOVED_RUNS`] runs in a row, each of several tries): then it is
    /// no longer taken for outside pushes, so a queue that wrongly sees
    /// the target move can't run the same entries for good. The caller
    /// falls back to what it did before (a batch to one entry, an entry
    /// alone to a failure), and the count starts over.
    pub fn moved(&mut self) -> bool {
        self.moved += 1;
        if self.moved < MOVED_RUNS {
            return false;
        }
        self.moved = 0;
        true
    }

    /// No batch could be built: run the next entry on its own.
    pub fn run_single(&mut self) {
        self.single = true;
    }

    /// A run starts: its round of narrowing down a failed batch, from 1,
    /// while one is; `None` outside one.
    pub fn start_run(&mut self) -> Option<u32> {
        self.failing?;
        self.round += 1;
        Some(self.round)
    }

    /// Whether the next run may check several batches at once: not while
    /// a failure is narrowed down, which tests one prefix at a time.
    #[must_use]
    pub fn pipelines(&self) -> bool {
        !self.single && self.failing.is_none()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_batch_size_is_the_default_unless_set_and_stays_in_bounds() {
        let cases = [
            (None, DEFAULT_BATCH),
            (Some(0), 1),
            (Some(1), 1),
            (Some(3), 3),
            (Some(50), MAX_BATCH),
        ];
        for (set, size) in cases {
            assert_eq!(batch_size(set), size, "{set:?}");
        }
    }

    #[test]
    fn a_failed_batch_is_halved_until_its_culprit_runs_alone() {
        let mut planner = Planner::default();
        assert_eq!(planner.next(4), 4);
        planner.failed(4);
        assert_eq!(planner.next(4), 2);
        // The first two pass and land; the failing prefix is two shorter.
        planner.landed(2);
        assert_eq!(planner.next(4), 1);
        planner.single_failed();
        // The culprit is out: the rest are tried together again, at the
        // size halved by both failures and grown by the pass.
        assert_eq!(planner.next(4), 2);
    }

    #[test]
    fn a_batch_of_one_entry_known_to_fail_runs_it_alone() {
        let mut planner = Planner::default();
        planner.failed(2);
        assert_eq!(planner.next(4), 1);
        planner.failed(1);
        assert_eq!(planner.next(4), 1);
    }

    #[test]
    fn repeated_failures_fall_back_to_one_at_a_time_and_passes_grow_it() {
        let mut planner = Planner::default();
        for _ in 0..4 {
            planner.single_failed();
        }
        assert_eq!(planner.next(8), 1);
        planner.landed(1);
        planner.landed(1);
        assert_eq!(planner.next(8), 3);
    }

    #[test]
    fn runs_that_keep_ending_moved_are_counted_until_one_lands_or_fails() {
        let mut planner = Planner::default();
        assert!(!planner.moved());
        assert!(!planner.moved());
        assert_eq!(planner.next(4), 4, "a moved target changes no size");
        assert!(planner.moved(), "the third in a row");
        assert!(!planner.moved(), "the count starts over");
        assert!(!planner.moved());
        planner.landed(1);
        assert!(!planner.moved(), "a landing ends the streak");
        assert!(!planner.moved());
        planner.failed(2);
        assert!(!planner.moved(), "so does a failure");
    }

    #[test]
    fn a_single_run_is_asked_for_once() {
        let mut planner = Planner::default();
        planner.run_single();
        assert_eq!(planner.next(4), 1);
        planner.landed(1);
        assert_eq!(planner.next(4), 4);
    }

    #[test]
    fn a_limit_of_one_turns_batches_off() {
        assert_eq!(Planner::default().next(1), 1);
        assert_eq!(Planner::default().next(0), 1);
    }

    #[test]
    fn the_pipeline_depth_is_one_unless_set_and_stays_in_bounds() {
        let cases = [
            (None, DEFAULT_PIPELINE),
            (Some(0), 1),
            (Some(3), 3),
            (Some(99), MAX_PIPELINE),
        ];
        for (set, depth) in cases {
            assert_eq!(pipeline_depth(set), depth, "{set:?}");
        }
    }

    #[test]
    fn a_failure_being_narrowed_down_checks_one_batch_at_a_time() {
        let mut planner = Planner::default();
        assert!(planner.pipelines());
        planner.failed(4);
        assert!(!planner.pipelines(), "bisecting");
        planner.landed(4);
        assert!(planner.pipelines(), "the failing prefix landed");
        planner.run_single();
        assert!(!planner.pipelines());
        planner.single_failed();
        assert!(planner.pipelines());
    }

    #[test]
    fn rounds_count_up_through_a_narrowing_and_start_again_with_the_next() {
        let mut planner = Planner::default();
        assert_eq!(planner.start_run(), None, "a batch outside a narrowing");
        planner.failed(4);
        assert_eq!(planner.start_run(), Some(1));
        planner.failed(2);
        assert_eq!(
            planner.start_run(),
            Some(2),
            "a failure inside it counts on"
        );
        planner.landed(1);
        assert_eq!(planner.start_run(), Some(3));
        planner.single_failed();
        assert_eq!(planner.start_run(), None, "the culprit is out");
        planner.failed(3);
        assert_eq!(planner.start_run(), Some(1), "a new narrowing starts at 1");
    }
}
