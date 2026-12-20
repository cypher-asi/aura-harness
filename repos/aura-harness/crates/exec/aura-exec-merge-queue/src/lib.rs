//! The software factory's merge queue.
//!
//! Layer: exec
//!
//! Every push an aura agent makes lands in its repo's queue
//! ([`QueuedPush`] is the marker the push tools put in their results).
//! The queue lands entries on the target branch one at a time: it
//! rebases each onto the latest target in a worktree of its own, runs the
//! repo's build and test there, and fast-forwards the target only when
//! they pass. A failed entry keeps its reason for the agent that pushed
//! it. The queue lives in the repo's common git dir
//! (`<git-common-dir>/aura/merge-queue.json`, with its full history in
//! `merge-history.jsonl` next to it), so every worktree of a repo shares
//! one queue and it survives restarts. Its worktree and build output live
//! outside `.git`, in a work folder under the user's cache folder
//! ([`RepoPaths`]).
//!
//! See `docs/software-factory.md` for the whole flow.
//!
//! - [`entry`]: what an entry is, and the push marker.
//! - [`state`]: the queue and every change to it, pure.
//! - [`store`]: the queue file and the one-processor-per-repo lock.
//! - [`history`]: every finished entry the queue file no longer keeps.
//! - [`lock`]: the operating system's file locks both are held with.
//! - [`config`]: the checks, and the config file's target.
//! - [`target`]: the target branch: the channel's setting, the committed
//!   config, or the remote's default branch.
//! - [`follow`]: a queue that follows its target as it changes.
//! - [`integrate`]: landing one entry with git, through its PR when the
//!   repo is on a [`forge`].
//! - [`forge`]: the PRs of a repo on GitHub.
//! - [`credentials`]: the GitHub login the queue's git pushes with.
//! - [`failure`]: the failing tests and their output, from a check's log.
//! - [`report`]: an entry's PR, why it failed, and why the queue holds.
//! - [`resolve`]: settling a merge that conflicted only in generated files.
//! - [`changelog`]: changelog fragments, assembled at release time.
//! - [`scan`]: queueing open PRs the queue never heard of.
//! - [`overlap`]: the files the work in flight changes, and where it overlaps.
//! - [`processor`]: the queue at work.
//! - `stale_locks`: clearing the git locks a crashed run left behind.
//! - [`start_commit`]: the one root members of a repo with no commit yet
//!   branch from, the same on every machine.
//! - [`lease`]: which of several queues of a repo may land.
//! - [`runner`]: a repo's queue on a machine of its own, the cloud runner.
//! - [`batch`]: several entries tested as one merge, when a repo's config
//!   asks for it, and narrowing down a failed one.
//! - [`tree`]: groups checked side by side on leaves, then merged and
//!   checked together at the root, when a repo's config asks for it.
//! - [`waiting`]: what each open entry waits for, in a sentence.
//! - [`live`]: each run's steps and check output as they happen.
//! - [`estimate`]: how long each step usually takes, and when a waiting
//!   entry should start.
//! - [`runs`]: every run, with its times, outcome and cause, in
//!   `merge-runs.jsonl`.

mod batch;
pub mod changelog;
mod checks;
pub mod commits;
mod config;
pub mod conflict_probe;
pub mod credentials;
mod entry;
mod error;
pub mod estimate;
pub mod failure;
mod follow;
pub mod forge;
mod git;
pub mod moved_roots;

/// How every merge the queue and `git_ship` make treats a folder one side
/// moved: a file the other side added in the old folder goes into the new
/// one, and the rename limit is high enough for a move of thousands of
/// files (the `repos/` move, `docs/monorepo.md` 10.6). Git's default
/// leaves such a file for a person to confirm, which would park every
/// entry that adds a changelog fragment across a move.
pub const MERGE_ACROSS_MOVES: [(&str, &str); 2] = [
    ("merge.directoryRenames", "true"),
    ("merge.renameLimit", "20000"),
];
mod history;
mod integrate;
pub mod lease;
pub mod live;
mod lock;
pub mod overlap;
mod processor;
pub mod repo;
mod report;
mod resolve;
pub mod runner;
pub mod runs;
pub mod scan;
mod shipped_from;
mod stale_locks;
pub mod start_commit;
mod state;
mod store;
mod target;
pub mod tree;
pub mod union_files;
mod waiting;

pub use batch::{BatchOutcome, DEFAULT_BATCH, DEFAULT_PIPELINE, MAX_BATCH, MAX_PIPELINE};
pub use checks::jail;
pub use checks::{
    run_check_in, run_check_on, CheckFailure, CheckJail, CheckLimits, PassedChecks, BASE_ENV,
    BATCH_ENV, DEFAULT_CHECK_SILENCE, TESTS_ENV, TIP_ENV,
};
pub use commits::{CommitLog, EntryCommit};
pub use config::{
    cloud_build_in, preship_in, target_in, Landing, QueueConfig, CONFIG_PATH, DEFAULT_TARGET,
    GIT_TIMEOUT,
};
pub use entry::{
    short_sha, EntryId, LinkedTodo, MergeEntry, MergeRequest, MergeStatus, Origin, QueuedPush,
    MERGE_QUEUE_KEY,
};
pub use error::QueueError;
pub use follow::{BuildIntegrator, TargetFollower};
pub use integrate::{CreditSource, GitIntegrator, Integrator, RepoPaths, LOGIN_EXPIRED};
pub use live::{
    CheckPulse, Feed, LiveEvent, LiveKind, LogChunk, LogQuery, Pulse, RunLogs, RunningTest, Stage,
    StageMark, Tone, PULSE_EVERY,
};
pub use lock::FileLock;
pub use processor::{ClaimNote, ClaimState, Limits, MergeQueue, Processor, QueueEvent, QueuePage};
pub use report::{Failure, FailureKind, Hold, HoldKind, PrRef, Suspect};
pub use runs::{RunCause, RunEntry, RunFacts, RunKind, RunRecord, RunResult, RUNS_FILE};
pub use shipped_from::ShippedFrom;
pub use state::{
    highest_landed_id, normalise_cause, waiting_detail, waits_on, Acted, Cause, Cleared, Delivery,
    Enqueued, HistoryMark, LeaseRelease, Naming, Paused, QueueAction, QueueState, Refused,
    RunOutcome, Streak, Unsent, KEPT_RELEASES, RETRY_BASE, RETRY_CAP, SYSTEMIC_BRANCHES,
    SYSTEMIC_RETRY,
};
pub use store::{QueueStore, QUEUE_FILE};
pub use target::{
    describe_target, learn_remote_default, resolve_target, resolve_target_blocking,
    set_target_setting, ResolvedTarget, TargetSource, SETTING_KEY,
};
pub use union_files::UnionFiles;
pub use waiting::{run_order, waits};
