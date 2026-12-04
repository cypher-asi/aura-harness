//! Merge lanes (`docs/merge-queue-runner.md` §7, Lanes): the queue as a tree of
//! lasting branches. Agents' pushes land on a lane (`aura-lane/<name>`),
//! tested there by the lane's own queue; a lane's tip lands on its
//! parent (another lane, or the target) as one entry of the parent's
//! queue; only the merge leader's queue moves the target. Lanes are named
//! in the target's [`LANES_FILE`]; without one there are none, and the
//! leader tests every push itself.
//!
//! - [`topology`]: the lanes file, read and checked.
//! - [`assign`]: which lane a push goes to.
//! - [`host`]: the leader running its lanes' queues beside its own.
//! - `feed`: each lane's tip into its parent's queue, a lane that fell
//!   behind brought up to its parent, and a lane whose tip failed there
//!   rebuilt on its parent's tip.
//!
//! ## Invariants
//!
//! - A lane moves only by its own queue's landings, fenced on its own
//!   lease ([`crate::lease::lane_lease_ref`]), or by the host's
//!   fast-forward to its parent and rebuild, fenced on the same lease.
//! - Nothing lands on a lane, or from a lane, through a PR: agents' PRs
//!   are into the target, and GitHub marks each merged once its head
//!   reaches the target inside a lane's tip.
//! - Every entry of the leader's and its lanes' queues has an id of one
//!   sequence ([`host::LaneHost`]), so an id names one entry everywhere.

pub mod assign;
mod feed;
pub mod host;
pub mod topology;

pub use assign::pick;
pub use feed::FeedReport;
pub use host::{LaneHost, LaneHostSpec};
pub use topology::{Lane, Topology, TopologyError, LANES_FILE};

/// What every lane's branch starts with.
pub const LANE_PREFIX: &str = "aura-lane/";

/// The branch of lane `name`.
#[must_use]
pub fn lane_branch(name: &str) -> String {
    format!("{LANE_PREFIX}{name}")
}

/// Whether `branch` is a lane's.
#[must_use]
pub fn is_lane_branch(branch: &str) -> bool {
    branch.starts_with(LANE_PREFIX)
}

/// The lane `branch` is the branch of, if it is one.
#[must_use]
pub fn lane_name(branch: &str) -> Option<&str> {
    branch
        .strip_prefix(LANE_PREFIX)
        .filter(|name| !name.is_empty())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_lanes_branch_names_it_and_no_agent_branch_is_a_lane() {
        assert_eq!(lane_branch("ui-1"), "aura-lane/ui-1");
        assert_eq!(lane_name("aura-lane/ui-1"), Some("ui-1"));
        assert!(is_lane_branch("aura-lane/ui-1"));
        assert!(!is_lane_branch("aura/fix-lanes-ABC1"));
        assert_eq!(lane_name("aura-lane/"), None);
        assert_eq!(lane_name("main"), None);
    }
}
