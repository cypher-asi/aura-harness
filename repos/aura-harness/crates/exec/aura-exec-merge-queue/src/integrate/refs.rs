//! The private refs an integrator fetches into: the target, the entry's
//! branch, and each batch entry's. Queues sharing a clone (the leader's
//! and its lanes', [`crate::lanes`]) each get refs of their own, so one's
//! fetch never moves another's.

use super::GitIntegrator;

/// Where the refs of a queue with no scope live.
const ROOT: &str = "refs/aura-queue";

/// One queue's private refs.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct QueueRefs {
    /// The target, as last fetched
    pub(super) target: String,
    /// The entry's branch, as last fetched
    pub(super) entry: String,
    /// Each batch entry's branch: `<batch>/<index>`
    pub(super) batch: String,
}

impl QueueRefs {
    /// The refs under `refs/aura-queue/<scope>/`, or right under
    /// `refs/aura-queue/` without a scope.
    pub(super) fn scoped(scope: Option<&str>) -> Self {
        let root = scope.map_or_else(|| ROOT.to_string(), |scope| format!("{ROOT}/{scope}"));
        Self {
            target: format!("{root}/target"),
            entry: format!("{root}/entry"),
            batch: format!("{root}/batch"),
        }
    }
}

impl Default for QueueRefs {
    fn default() -> Self {
        Self::scoped(None)
    }
}

impl GitIntegrator {
    /// This integrator, fetching into refs under
    /// `refs/aura-queue/<scope>/`: a lane's queue in a clone it shares.
    #[must_use]
    pub fn with_ref_scope(mut self, scope: &str) -> Self {
        self.refs = QueueRefs::scoped(Some(scope));
        self
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_scoped_queue_fetches_beside_the_root_queue_never_over_it() {
        let root = QueueRefs::default();
        assert_eq!(root.target, "refs/aura-queue/target");
        assert_eq!(root.entry, "refs/aura-queue/entry");
        let lane = QueueRefs::scoped(Some("lanes/ui-1"));
        assert_eq!(lane.target, "refs/aura-queue/lanes/ui-1/target");
        assert_eq!(lane.batch, "refs/aura-queue/lanes/ui-1/batch");
        assert!(!lane.target.starts_with(&format!("{}/", root.target)));
    }
}
