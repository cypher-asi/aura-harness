//! One turn at a time per agent: a turn asked for while the agent's
//! machine has one under way already (one its mail started, one whose
//! stream dropped, one asked for before this hub started) waits for it
//! to end, instead of running the agent twice at once.

use std::time::Duration;

use aura_core_protocol::RuntimeRequest;
use tokio::sync::mpsc;
use tokio_util::sync::CancellationToken;

use super::node_client::{NodeClient, RunStart};
use super::turn::RemoteEvent;
use crate::{CloudError, CloudResult};

/// How often a node is asked again while its agent's other turn runs.
#[cfg(not(test))]
const BUSY_RETRY: Duration = Duration::from_secs(5);
#[cfg(test)]
const BUSY_RETRY: Duration = Duration::from_millis(20);

/// Longest a turn waits for the one already under way on its machine.
/// Past it the turn fails, so a machine stuck on a turn shows as a
/// failure its peers and the stall sweep see, rather than as a turn that
/// runs until the six-hour turn timeout.
const BUSY_LIMIT: Duration = Duration::from_secs(20 * 60);

/// What a turn's chat says while it waits, the status that tells a front
/// end the turn waits on its machine.
pub const WAITING: &str = "Waiting for the turn already running on its machine";

/// Start the chat run `request` asks for on `node` once its agent has no
/// turn under way there, showing on `tx` that it waits. Returns the
/// node's answer. The wait is bounded by [`BUSY_LIMIT`].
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
) -> CloudResult<serde_json::Value> {
    let deadline = tokio::time::Instant::now() + BUSY_LIMIT;
    let mut told = false;
    loop {
        let run = match node.start_run(request).await? {
            RunStart::Started(started) => return Ok(started),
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
        let retry = tokio::time::Instant::now() + BUSY_RETRY;
        tokio::select! {
            biased;
            () = cancel.cancelled() => return Err(stopped(node, "cancelled")),
            () = tokio::time::sleep_until(retry.min(deadline)) => {}
        }
        if tokio::time::Instant::now() >= deadline {
            tracing::warn!(node = node.node(), %run, limit = ?BUSY_LIMIT, "stopped waiting to start a turn after the node reported busy");
            return Err(CloudError::BusyWaitExpired {
                observed: run,
                after: BUSY_LIMIT,
            });
        }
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
mod tests {
    use super::*;
    use crate::hub::request::{chat_request, TurnAsk};
    use aura_config::BoxdToken;
    use aura_core_types::AgentId;
    use axum::http::StatusCode;
    use axum::routing::post;
    use axum::{Json, Router};
    use std::sync::atomic::{AtomicUsize, Ordering};
    use std::sync::Arc;

    /// A node that turns the first `busy` runs away as `agent_busy`,
    /// then starts them; returns its base URL and the runs asked for.
    async fn node(busy: usize) -> (NodeClient, Arc<AtomicUsize>) {
        let asked = Arc::new(AtomicUsize::new(0));
        let counted = Arc::clone(&asked);
        let router = Router::new().route(
            "/v1/run",
            post(move || {
                let n = counted.fetch_add(1, Ordering::SeqCst);
                async move {
                    if n < busy {
                        let body = serde_json::json!({"code": "agent_busy", "run_id": "secret", "busy_activity": "command_error", "error": "secret stderr"});
                        (StatusCode::CONFLICT, Json(body))
                    } else {
                        let body =
                            serde_json::json!({"run_id": "r2", "event_stream_url": "/stream/r2"});
                        (StatusCode::CREATED, Json(body))
                    }
                }
            }),
        );
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0")
            .await
            .expect("bind");
        let addr = listener.local_addr().expect("addr");
        tokio::spawn(async move {
            let _ = axum::serve(listener, router).await;
        });
        let client = NodeClient::new(
            "aura-a",
            format!("http://{addr}"),
            BoxdToken::new("node-token-0123456"),
        );
        (client, asked)
    }

    #[tokio::test]
    async fn a_turn_waits_for_the_one_under_way_on_its_machine_then_starts() {
        let (node, asked) = node(2).await;
        let request = chat_request(AgentId::new([1; 32]), &TurnAsk::default());
        let (tx, mut rx) = mpsc::channel(8);
        let started = start_when_free(&node, &request, &tx, &CancellationToken::new())
            .await
            .expect("started");
        assert_eq!(
            started["run_id"], "r2",
            "its own run, once the other turn ended"
        );
        assert_eq!(asked.load(Ordering::SeqCst), 3);
        assert_eq!(
            rx.try_recv().ok(),
            Some(RemoteEvent::Status(WAITING.into())),
            "said once"
        );
        assert!(rx.try_recv().is_err());
    }

    #[tokio::test]
    async fn stopping_a_waiting_turn_starts_nothing() {
        let (node, asked) = node(usize::MAX).await;
        let request = chat_request(AgentId::new([1; 32]), &TurnAsk::default());
        let (tx, mut rx) = mpsc::channel(8);
        let cancel = CancellationToken::new();
        let (waited, ()) = tokio::join!(start_when_free(&node, &request, &tx, &cancel), async {
            assert_eq!(rx.recv().await, Some(RemoteEvent::Status(WAITING.into())));
            cancel.cancel();
        });
        assert!(matches!(waited, Err(CloudError::BadState { state, .. }) if state == "cancelled"));
        assert_eq!(asked.load(Ordering::SeqCst), 1);
    }

    #[tokio::test]
    async fn a_machine_that_stays_busy_fails_the_turn_after_its_own_limit() {
        let (node, asked) = node(usize::MAX).await;
        let request = chat_request(AgentId::new([1; 32]), &TurnAsk::default());
        let (tx, mut rx) = mpsc::channel(8);
        let cancel = CancellationToken::new();
        let (waited, ()) = tokio::join!(start_when_free(&node, &request, &tx, &cancel), async {
            assert_eq!(rx.recv().await, Some(RemoteEvent::Status(WAITING.into())));
            // Pause only after the real HTTP exchange, then expire the wait without another POST.
            tokio::time::pause();
            tokio::time::advance(BUSY_LIMIT).await;
        });
        let err = waited.expect_err("busy at the deadline");
        assert!(matches!(err, CloudError::BusyWaitExpired { .. }));
        let chat = err.to_string();
        assert!(chat.contains("This turn did not start"), "{chat}");
        assert!(chat.contains("run_command reported an error"), "{chat}");
        assert!(chat.contains("queued follow-ups before retrying"), "{chat}");
        assert!(!chat.contains("secret"), "{chat}");
        assert_eq!(asked.load(Ordering::SeqCst), 1);
    }

    #[tokio::test]
    async fn a_turn_no_one_watches_does_not_wait_or_start() {
        let (node, asked) = node(usize::MAX).await;
        let request = chat_request(AgentId::new([1; 32]), &TurnAsk::default());
        let (tx, rx) = mpsc::channel(8);
        drop(rx);
        let waited = start_when_free(&node, &request, &tx, &CancellationToken::new()).await;
        assert!(
            matches!(&waited, Err(CloudError::BadState { state, .. }) if state == "no longer watched"),
            "{waited:?}"
        );
        assert_eq!(asked.load(Ordering::SeqCst), 1, "asked once, then stopped");
    }
}
