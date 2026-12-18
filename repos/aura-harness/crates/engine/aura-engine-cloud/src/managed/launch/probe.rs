//! The probe phase (`docs/cloud-boot/phases.md`, 12): the first command
//! run in the agent's workspace on its launched node.
//!
//! A managed node has no shell for the hub: boxd's exec is the API's, and
//! the node's terminal listens on loopback only. So the probe is the
//! node's authenticated, read-only workspace inspection
//! (`/v1/workspace/work`, `Inspect`), which runs [`PROBE_COMMAND`] in
//! `/workspace` for this member only. It answers only once the workspace
//! is a real checkout of its own and the node hosts this member, which
//! the record import makes it. The commit the sync seeded is already
//! confirmed by the node's receipt of the upload (`x-aura-commit`).
//!
//! # Failure modes
//!
//! Any answer but an inspection is `SHELL_PROBE_FAILED` with the node's
//! fixed failure text, masked. The caller cancels the launch.

use std::time::Duration;

use aura_launch::wire::messages;
use aura_launch::wire::MaskedTail;

use crate::hub::managed_work;
use crate::hub::node_client::NodeClient;
use crate::work_recovery::{WorkReply, WorkRequest};
use crate::{CloudError, CloudResult};

/// What the node's inspection runs first in the workspace.
pub(crate) const PROBE_COMMAND: &str = "git status --porcelain";
/// Longest the probe waits for the node.
pub(crate) const PROBE_TIMEOUT: Duration = Duration::from_secs(30);

/// Run the probe for `member` on `node`.
///
/// # Errors
/// `SHELL_PROBE_FAILED` ([`CloudError::Launch`]) when the node does not
/// answer with an inspection of the workspace.
pub(crate) async fn probe(node: &NodeClient, member: &str) -> CloudResult<()> {
    let inspect = WorkRequest::Inspect {
        member: member.to_owned(),
    };
    match managed_work::request(node, inspect, PROBE_TIMEOUT).await {
        Ok(WorkReply::Inspection { .. }) => Ok(()),
        Ok(WorkReply::Recovery { .. }) => Err(failed("the node answered with a recovery report")),
        Err(CloudError::Node { message, .. }) => Err(failed(&message)),
        Err(other) => Err(failed(&other.to_string())),
    }
}

fn failed(said: &str) -> CloudError {
    CloudError::Launch(Box::new(messages::shell_probe_failed(
        PROBE_COMMAND,
        None,
        &MaskedTail::from_output(said),
    )))
}

#[cfg(test)]
mod tests;
