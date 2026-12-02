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
//! - [`sync`]: deciding and making the fast-forward.
//! - [`review`]: checking out a branch for review, and going back.
//! - [`state`]: how it stands, as the coordinator and channel see it.
//!
//! ## Invariants
//!
//! - **No local work is lost.** The target moves only by fast-forward:
//!   `merge --ff-only` where it is checked out, else a `fetch .` without
//!   `+`, which git refuses for a non-fast-forward or a branch checked
//!   out anywhere. A checked-out target moves only when no uncommitted
//!   path there is one the update changes, and nothing is under way.
//!   A branch with commits origin lacks is never moved.
//! - **Nothing is forced or pushed.** The guard ([`git::check_args`])
//!   refuses `push`, `reset`, `clean`, `stash`, forcing and discarding
//!   arguments, a merge that isn't `--ff-only`, and a forced refspec that
//!   writes anything but a remote-tracking ref.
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
//! - Origin's target rewritten: local is then neither ahead nor behind
//!   alone (diverged) and is left as it is.

pub(crate) mod git;
pub(crate) mod observe;
pub(crate) mod review;
pub(crate) mod state;
pub(crate) mod sync;

#[cfg(test)]
pub(crate) mod tests;

pub(crate) use observe::Repo;
pub(crate) use review::{check_out, Reviewed};
pub(crate) use state::{SyncKind, SyncState};
pub(crate) use sync::{settle, sync, Moved, Synced};
