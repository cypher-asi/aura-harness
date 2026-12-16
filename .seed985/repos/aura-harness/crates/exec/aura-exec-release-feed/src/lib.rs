//! # aura-exec-release-feed
//!
//! Layer: exec
//!
//! The release feed behind the Dev app's Features page
//! (`docs/release-feed.md`): every change that lands on a repo's target
//! branch is read from git, classified by an LLM (kind, title, summary,
//! area) and stored as a [`ReleaseRecord`] keyed by its merge commit.
//!
//! - [`landing`]: a landing, from a merged queue entry or from a commit of
//!   the target's history.
//! - [`input`]: what the classifier reads of a landing, from git.
//! - [`classify`]: the model call behind [`LandingClassifier`], and
//!   reading its answer.
//! - [`fallback`]: the record made without a model.
//! - [`feed`]: storing landings, idempotently, and retrying fallbacks.
//! - [`follow`]: the hook on a merge queue's events, and the worker that
//!   backfills, catches up and retries.
//!
//! ## Invariants
//!
//! - Nothing here can block or fail a landing: the hook runs after the
//!   queue announced it, each landing in a task of its own, and every
//!   failure (git, the model, its answer) ends in a fallback record.
//! - Every model call has a time limit, and so does every git command.
//! - A merge commit has at most one record. A record a model wrote is
//!   never asked about again; a fallback is upgraded in place.
//! - Logs never carry prompts or replies.
//!
//! ## Git
//!
//! Like the merge queue, this crate runs `git` itself (a declared
//! exception to the executor rule, `docs/invariants.md` §1): it only
//! reads (`log`, `show`, `diff`, `rev-list`, `cat-file`, `rev-parse`) and
//! fetches the target into a private ref, `refs/aura-release-feed/<target>`,
//! never touching a branch or a worktree.

#![forbid(unsafe_code)]

pub mod classify;
pub mod fallback;
pub mod feed;
pub mod follow;
mod git;
pub mod input;
pub mod landing;

pub use aura_core_types::release_feed::{ReleaseKind, ReleaseRecord};
pub use classify::{Classified, ClassifyError, LandingClassifier};
pub use feed::{FeedRepo, Limits, ReleaseFeed};
pub use follow::{follow, worker, WorkerPace};
pub use landing::Landing;
