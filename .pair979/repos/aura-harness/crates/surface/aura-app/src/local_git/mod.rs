//! The local git agent: keeps the user's own checkout in step with what
//! lands on origin, checks out a member's branch there for review when
//! asked, and says when local is out of step and why.
//!
//! When a channel's coordinator runs on this computer but its members
//! work on cloud machines, their work reaches origin through the merge
//! queue and the user's checkout falls behind. Cloud members can't reach
//! the checkout, so this runs on the hub. The hub's side, which starts
//! one per repo and keeps it running, is `event_loop::local_git`.
//!
//! - [`git`]: the commands it may run, and the guard on their arguments.
//! - [`observe`]: where the checkout stands against origin.
//! - [`sync`]: deciding and making the fast-forward, or the recovery of
//!   a diverged target.
//! - [`sweep`]: deleting member branches that hold no work of their own.
//! - [`review`]: checking out a branch for review, and going back.
//! - [`state`]: how it stands, as the coordinator and channel see it.
//!
//! ## Invariants
//!
//! - **No local work is lost.** The target moves by fast-forward:
//!   `merge --ff-only` where it is checked out, else a `fetch .` without
//!   `+`, which git refuses for a non-fast-forward or a branch checked
//!   out anywhere. A checked-out target moves only when no uncommitted
//!   path there is one the update changes, and nothing is under way.
//!   A target that is only ahead of origin is never moved. A diverged one
//!   moves only after its commits are on a branch of their own, under the
//!   same conditions, with `reset --keep` or an `update-ref` from the tip
//!   it was read at ([`sync`]).
//! - **A branch goes only when its commits stay.** The sweep deletes
//!   member branches that no live member owns, no worktree has checked
//!   out and origin lacks, and only when another ref holds every commit
//!   on them ([`sweep`]).
//! - **Nothing is forced or pushed.** The guard ([`git::check_args`])
//!   refuses `push`, `clean`, unscoped stashes, forcing and discarding arguments,
//!   a merge that isn't `--ff-only`, a forced refspec that writes
//!   anything but a remote-tracking ref, and any `branch`, `reset` or
//!   `update-ref` but the few shapes above.
//! - **A review switch keeps every change.** The checkout switches only
//!   with no uncommitted change to a tracked file; git refuses a switch
//!   that would overwrite an untracked one.
//!
//! ## Assumptions
//!
//! - The remote is `origin`, and `git fetch` reaches it with the user's
//!   own git credentials (no prompt: `GIT_TERMINAL_PROMPT=0`).
//! - The user's checkout is the repo's main worktree.
//!
//! ## Failure modes
//!
//! - A failed fetch changes nothing; the hub counts it, and says origin
//!   is unavailable after several in a row.
//! - A move that would clash is not made; the state says why (blocked)
//!   until the user's work no longer clashes.
//! - Local commits on the target while origin moved on (or origin's
//!   target rewritten): local is diverged; its commits go to
//!   `aura/recovered-<target>-<sha8>` and it follows origin, unless
//!   `AURA_LOCAL_GIT_RECOVER=off`, which leaves it as it is.

pub(crate) mod git;
pub(crate) mod observe;
pub(crate) mod review;
pub(crate) mod stash;
pub(crate) mod state;
pub(crate) mod sweep;
pub(crate) mod sync;

#[cfg(test)]
pub(crate) mod tests;

pub(crate) use observe::Repo;
pub(crate) use review::{check_out, Reviewed};
pub(crate) use state::{SyncKind, SyncState};
pub(crate) use sweep::{sweep, Swept};
pub(crate) use sync::{settle, sync, Moved, Recovered, Synced};
