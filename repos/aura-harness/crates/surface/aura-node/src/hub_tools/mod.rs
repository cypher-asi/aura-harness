//! Integration tools a cloud agent calls through its hub (phase C2 of
//! `docs/render-network-and-vault.md`).
//!
//! The hub lists the tools in the run request
//! ([`aura_core_protocol::AgentCapabilities::hub_tools`]); a cloud
//! node's session registers one [`HubIntegrationTool`] per entry, and each
//! call goes up the hub socket as [`MeshFrame::IntegrationCall`]. The
//! hub runs it with the credential it keeps and answers with
//! [`MeshFrame::IntegrationResult`]. No credential reaches this machine.
//!
//! ## Failure modes
//!
//! Every one fails the call with a message the agent can act on; none
//! is retried, since a call that reached the hub may already have spent:
//!
//! - no hub socket within [`LINK_WAIT`]: the app is closed;
//! - a hub whose hello says a mesh protocol older than
//!   [`INTEGRATION_CALLS_SINCE`]: the app is older than this node;
//! - the socket closing while the call runs;
//! - no answer within the tool's time plus [`ANSWER_GRACE`].

mod ship_relay;
#[cfg(test)]
mod ship_relay_tests;
#[cfg(test)]
mod tests;
mod tool;
mod transfer;
#[cfg(test)]
mod transfer_tests;

use std::collections::HashMap;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::Duration;

use aura_core_protocol::cloud::{
    IntegrationCall, IntegrationResult, MeshFrame, INTEGRATION_CALLS_SINCE, MAX_CALL_ARGS_BYTES,
};
use parking_lot::Mutex;
use tokio::sync::{mpsc, oneshot, watch};

pub(crate) use ship_relay::HubShipRelay;
pub(crate) use tool::{mode_class, HubIntegrationTool};
pub(crate) use transfer::NodeTransferTool;

use aura_exec_tools::render_network::transfer::Transfers;
use std::sync::Arc;

/// How long a call waits for a hub socket that has said hello.
pub(crate) const LINK_WAIT: Duration = Duration::from_secs(10);

/// How much longer than the tool's own time a call waits for the answer:
/// the trip both ways and the hub's queue.
pub(crate) const ANSWER_GRACE: Duration = Duration::from_secs(15);

/// Why a call fails when no hub socket is open.
pub(crate) const NO_LINK: &str =
    "no link to the app (hub): integration tools run only while the app is running";

/// Why a call fails when its socket closed before the answer came.
pub(crate) const DROPPED: &str = "the link to the app dropped while the call ran; it may have \
     run on the hub, check before repeating it";

/// The hub socket as integration calls see it.
#[derive(Debug, Clone, Default)]
struct LinkState {
    /// The socket's outbox, while one is open.
    tx: Option<mpsc::UnboundedSender<MeshFrame>>,
    /// The mesh protocol the hub's hello said; `None` until it arrives.
    protocol: Option<u32>,
}

impl LinkState {
    fn is_ready(&self) -> bool {
        self.tx.is_some() && self.protocol.is_some()
    }
}

/// Calls this node sent to its hub, waiting for their answers.
#[derive(Debug)]
pub struct HubCalls {
    link: watch::Sender<LinkState>,
    next_id: AtomicU64,
    pending: Mutex<HashMap<u64, oneshot::Sender<IntegrationResult>>>,
    /// Transfers this machine runs itself (Render Network, phase R4)
    transfers: Arc<Transfers>,
}

impl Default for HubCalls {
    fn default() -> Self {
        Self::new()
    }
}

impl HubCalls {
    /// No socket yet, no calls.
    #[must_use]
    pub fn new() -> Self {
        Self::with_transfers(Arc::new(Transfers::new(reqwest::Client::new())))
    }

    /// No socket yet, no calls, transfers run on `transfers`.
    #[must_use]
    pub fn with_transfers(transfers: Arc<Transfers>) -> Self {
        Self {
            link: watch::Sender::new(LinkState::default()),
            next_id: AtomicU64::new(1),
            pending: Mutex::new(HashMap::new()),
            transfers,
        }
    }

    /// The transfers this machine runs itself.
    #[must_use]
    pub fn transfers(&self) -> &Arc<Transfers> {
        &self.transfers
    }

    /// A hub socket opened with outbox `tx`; calls wait for its hello.
    pub fn attach(&self, tx: mpsc::UnboundedSender<MeshFrame>) {
        self.link.send_replace(LinkState {
            tx: Some(tx),
            protocol: None,
        });
    }

    /// The hub on the socket with outbox `tx` said it speaks mesh
    /// `protocol`.
    pub fn hub_said(&self, tx: &mpsc::UnboundedSender<MeshFrame>, protocol: u32) {
        self.link.send_if_modified(|link| {
            let current = link.tx.as_ref().is_some_and(|open| open.same_channel(tx));
            if current {
                link.protocol = Some(protocol);
            }
            current
        });
    }

    /// The socket with outbox `tx` closed. When it was the current one,
    /// every call still waiting fails: it may have run on the hub, so it
    /// is not sent again.
    pub fn detach(&self, tx: &mpsc::UnboundedSender<MeshFrame>) {
        let current = self.link.send_if_modified(|link| {
            let current = link.tx.as_ref().is_some_and(|open| open.same_channel(tx));
            if current {
                *link = LinkState::default();
            }
            current
        });
        if !current {
            return;
        }
        let waiting: Vec<(u64, oneshot::Sender<IntegrationResult>)> =
            self.pending.lock().drain().collect();
        for (call_id, answer) in waiting {
            let _ = answer.send(IntegrationResult::failed(call_id, DROPPED));
        }
    }

    /// The hub's answer to a call; one for a call no longer waiting (it
    /// timed out or its turn stopped) is dropped.
    pub fn answered(&self, result: IntegrationResult) {
        let waiting = self.pending.lock().remove(&result.call_id);
        match waiting {
            Some(answer) => {
                let _ = answer.send(result);
            }
            None => tracing::debug!(
                call = result.call_id,
                "dropping the answer to an integration call no longer waiting"
            ),
        }
    }

    /// How many calls wait for an answer.
    #[cfg(test)]
    #[must_use]
    pub(crate) fn waiting(&self) -> usize {
        self.pending.lock().len()
    }

    /// Run `tool` with `args` on the hub for `agent` (hex), giving it
    /// `timeout` there.
    ///
    /// # Errors
    ///
    /// The call couldn't be sent, the hub refused it or it failed there;
    /// the message says which, for the agent to read.
    pub async fn call(
        &self,
        agent: &str,
        tool: &str,
        args: serde_json::Value,
        timeout: Duration,
    ) -> Result<serde_json::Value, String> {
        check_args_size(&args)?;
        let tx = self.ready_link().await?;
        let call_id = self.next_id.fetch_add(1, Ordering::Relaxed);
        let (answer_tx, answer_rx) = oneshot::channel();
        self.pending.lock().insert(call_id, answer_tx);
        // Leaves no entry behind when the turn stops mid-call.
        let _waiting = Waiting {
            calls: self,
            call_id,
        };
        let frame = MeshFrame::IntegrationCall(IntegrationCall {
            call_id,
            agent: agent.to_string(),
            tool: tool.to_string(),
            args,
        });
        if tx.send(frame).is_err() {
            return Err(NO_LINK.to_string());
        }
        let wait = timeout.saturating_add(ANSWER_GRACE);
        match tokio::time::timeout(wait, answer_rx).await {
            Ok(Ok(result)) => result.into_result(),
            Ok(Err(_)) => Err(DROPPED.to_string()),
            Err(_) => Err(format!(
                "the app didn't answer within {}s; the call may still run there, check before \
                 repeating it",
                wait.as_secs()
            )),
        }
    }

    /// The open socket's outbox once its hub has said hello, waiting up
    /// to [`LINK_WAIT`].
    async fn ready_link(&self) -> Result<mpsc::UnboundedSender<MeshFrame>, String> {
        let mut link = self.link.subscribe();
        let ready = tokio::time::timeout(LINK_WAIT, link.wait_for(LinkState::is_ready)).await;
        let state = match ready {
            Ok(Ok(state)) => state.clone(),
            Ok(Err(_)) | Err(_) => return Err(NO_LINK.to_string()),
        };
        let (Some(tx), Some(protocol)) = (state.tx, state.protocol) else {
            return Err(NO_LINK.to_string());
        };
        if protocol < INTEGRATION_CALLS_SINCE {
            return Err(format!(
                "the app is older than this machine's aura (mesh protocol {protocol}, \
                 integration calls need {INTEGRATION_CALLS_SINCE}); update the app"
            ));
        }
        Ok(tx)
    }
}

/// [`MAX_CALL_ARGS_BYTES`], checked before anything is sent.
fn check_args_size(args: &serde_json::Value) -> Result<(), String> {
    let size = serde_json::to_vec(args).map_or(usize::MAX, |bytes| bytes.len());
    if size > MAX_CALL_ARGS_BYTES {
        return Err(format!(
            "the arguments are {size} bytes; integration calls take at most \
             {MAX_CALL_ARGS_BYTES}"
        ));
    }
    Ok(())
}

/// A call's place among the waiting, given up when the call ends.
struct Waiting<'a> {
    calls: &'a HubCalls,
    call_id: u64,
}

impl Drop for Waiting<'_> {
    fn drop(&mut self) {
        self.calls.pending.lock().remove(&self.call_id);
    }
}
