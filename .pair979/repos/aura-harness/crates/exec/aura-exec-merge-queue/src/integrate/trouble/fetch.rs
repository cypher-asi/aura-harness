//! A fetch that failed: whose trouble it is.

use super::{lacks_ref, missing_branch, runner_hold};
use crate::entry::MergeEntry;
use crate::error::QueueError;
use crate::integrate::{GitIntegrator, Stop};

impl GitIntegrator {
    /// How a fetch of the target and `entry`'s branch from `remote` that
    /// failed with `error` stops. A target the remote lacks holds: every
    /// entry would fail the same way. A missing entry branch is asked of
    /// the remote again ([`missing_branch`]). Anything else is read as any
    /// git error is ([`Stop::from`]).
    pub(in crate::integrate) async fn fetch_failed(
        &self,
        entry: &MergeEntry,
        remote: &str,
        error: QueueError,
    ) -> Stop {
        let QueueError::Git { reason, .. } = &error else {
            return Stop::from(error);
        };
        let target = &self.config.target;
        if lacks_ref(reason, &format!("refs/heads/{target}")) {
            // The fetch asked whether the remote is unstarted first
            // (`super::super::fetch`): it has other branches.
            return Stop::Hold(Box::new(runner_hold(
                format!(
                    "{remote} has no branch {target} to merge onto, and it has other branches, \
                     so the queue won't create it; set the channel's target branch"
                ),
                None,
                Some(reason.clone()),
            )));
        }
        let branch = format!("refs/heads/{}", entry.branch);
        if !lacks_ref(reason, &branch) {
            return Stop::from(error);
        }
        match self.remote_ok(&["ls-remote", remote, &branch]).await {
            Ok(listed) => missing_branch(&entry.branch, remote, &listed, reason),
            Err(asked) => Stop::from(asked),
        }
    }

    /// The hold of a queue whose local target branch doesn't exist.
    pub(in crate::integrate) fn no_local_target(&self) -> Stop {
        let target = &self.config.target;
        Stop::Hold(Box::new(runner_hold(
            format!("the target branch {target} does not exist in the queue's repo"),
            None,
            None,
        )))
    }
}
