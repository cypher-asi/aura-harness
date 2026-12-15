//! One turn at a time per agent: a turn asked for while the agent's
//! machine has one under way already (one its mail started, one whose
//! stream dropped, one asked for before this hub started) waits for it
//! to end, showing its progress, instead of running the agent twice at
//! once. Restart recovery adopts the surviving run immediately.

use std::time::Duration;

use aura_core_protocol::RuntimeRequest;
use tokio::sync::mpsc;
use tokio_util::sync::CancellationToken;

use super::node_client::{NodeClient, RunStart};
use super::turn::RemoteEvent;
use crate::{CloudError, CloudResult};

mod progress;

/// How often a node is asked again while its agent's other turn runs.
#[cfg(not(test))]
const BUSY_RETRY: Duration = Duration::from_secs(5);
#[cfg(test)]
const BUSY_RETRY: Duration = Duration::from_millis(20);

/// Longest a turn waits for the one already under way on its machine.
/// Past it the turn fails, so a machine stuck on a turn shows as a
/// failure its peers and the stall sweep see, rather than as a turn that
/// runs until the six-hour turn timeout.
#[cfg(not(test))]
const BUSY_LIMIT: Duration = Duration::from_secs(20 * 60);
#[cfg(test)]
const BUSY_LIMIT: Duration = Duration::from_millis(200);

/// What a turn's chat says while it waits, the status that tells a front
/// end the turn waits on its machine.
pub const WAITING: &str = "Waiting for the turn already running on its machine";

/// Start the chat run `request` asks for on `node` once its agent has no
/// turn under way there, showing on `tx` that it waits. Returns the
/// node's answer. The wait is bounded by [`BUSY_LIMIT`]. When
/// `resume_existing`, return the busy run for the caller to follow;
/// the original work survived and needs no recovery prompt.
///
/// # Errors
///
/// When the node can't be asked or refuses the run, `cancel` stops the
/// wait, nothing takes the turn's events any more, or the other turn
/// is still under way after [`BUSY_LIMIT`].
pub(super) async fn start_when_free(
    node: &NodeClient,
    request: &RuntimeRequest,
    tx: &mpsc::Sender<RemoteEvent>,
    cancel: &CancellationToken,
    resume_existing: bool,
) -> CloudResult<RunStart> {
    let deadline = tokio::time::Instant::now() + BUSY_LIMIT;
    let mut told = false;
    let mut progress = progress::Watch::default();
    loop {
        let run = match node.start_run(request).await? {
            started @ RunStart::Started(_) => return Ok(started),
            busy @ RunStart::Busy(_) if resume_existing => return Ok(busy),
            RunStart::Busy(run) => run,
        };
        if !told {
            told = true;
            tracing::info!(node = node.node(), %run, "the agent has a turn under way on its machine; waiting for it");
            // A closed channel means the turn's events go nowhere: its
            // run would stream to no one, so it doesn't start.
            if tx.send(RemoteEvent::Status(WAITING.into())).await.is_err() {
                return Err(stopped(node, "no longer watched"));
            }
        }
        progress.wait(node, &run, tx, cancel, deadline).await?;
    }
}

/// Why a wait for the turn under way on `node` stopped, `state`.
fn stopped(node: &NodeClient, state: &str) -> CloudError {
    CloudError::BadState {
        machine: node.node().into(),
        state: state.into(),
        op: "wait for the turn under way",
    }
}

#[cfg(test)]
mod tests;
