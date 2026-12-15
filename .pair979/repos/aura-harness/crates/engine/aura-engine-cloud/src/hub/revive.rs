//! A turn whose node boxd's proxy couldn't reach: the node waited for,
//! else its domain pinned to it again or the node started again on its
//! machine, and the turn started on it once more. Its prompt never went
//! out, so the turn runs once.

use tokio::sync::mpsc;
use tokio_util::sync::CancellationToken;

use super::follow::StreamEnd;
use super::node_client::{is_unreachable, NodeClient, READY_TIMEOUT};
use super::turn::TurnPrompt;
use super::{CloudHub, RemoteEvent};
use crate::fleet::Revival;
use crate::{CloudError, CloudResult};

impl CloudHub {
    /// [`Self::drive_turn`] on `node`; when boxd's proxy couldn't reach the
    /// node to start the run, even after its retries, wait for the node
    /// once more and start it on the node as the hub knows it now (its
    /// tokens may have changed with a restart). The run never started, so
    /// its prompt never went out: the turn runs once. Returns the node it
    /// ran on, the run and how the turn ended.
    pub(super) async fn drive_reaching(
        &self,
        node: NodeClient,
        turn: &TurnPrompt,
        tx: &mpsc::Sender<RemoteEvent>,
        cancel: &CancellationToken,
    ) -> (NodeClient, Option<String>, StreamEnd) {
        let (run_id, end) = self.drive_turn(&node, turn, tx, cancel).await;
        let unreached =
            matches!(&end, StreamEnd::Seen(Err(err)) if run_id.is_none() && is_unreachable(err));
        if !unreached {
            return (node, run_id, end);
        }
        let hex = turn.agent.to_hex();
        tracing::info!(agent = %hex, "boxd couldn't reach the node to start the turn; reviving it");
        match self.revive(&hex).await {
            Ok(again) => {
                let (run_id, end) = self.drive_turn(&again, turn, tx, cancel).await;
                (again, run_id, end)
            }
            Err(err) => (node, run_id, StreamEnd::Seen(Err(err))),
        }
    }

    /// A node of `hex` that answers again: waited for once more, else its
    /// domain pinned to it again, or it started again on its machine and
    /// claimed ([`crate::fleet::VmFleet::revive_node`]).
    ///
    /// # Errors
    ///
    /// Why it couldn't be had, saying what to do when only boxd's proxy
    /// can't reach it.
    pub(super) async fn revive(&self, hex: &str) -> CloudResult<NodeClient> {
        let again = self.node(hex)?;
        if again.wait_ready(READY_TIMEOUT).await {
            return Ok(again);
        }
        let machine = self
            .fleet
            .view(hex)
            .map_or_else(|| hex.to_string(), |view| view.machine.name);
        let still = match self.fleet.revive_node(hex).await? {
            Revival::Restarted => "it was started again but boxd's proxy still can't reach it",
            Revival::Repinned(_) => {
                "its domain was pinned to its node again, but boxd's proxy still can't reach \
                 it; move the agent to a new machine (/local, then /cloud)"
            }
            Revival::ProxyOnly => {
                return Err(unreachable(
                    &machine,
                    "its node runs and its domain points at it, but boxd's proxy can't reach \
                     it; move the agent to a new machine (/local, then /cloud)",
                ))
            }
        };
        let again = self.node(hex)?;
        if again.wait_ready(READY_TIMEOUT).await {
            return Ok(again);
        }
        Err(unreachable(&machine, still))
    }
}

/// The error of a turn whose node boxd's proxy can't reach, `why`.
fn unreachable(machine: &str, why: &str) -> CloudError {
    CloudError::Node {
        node: machine.to_string(),
        op: "run",
        message: format!("boxd proxy returned 502 Bad Gateway (node not reachable): {why}"),
    }
}
