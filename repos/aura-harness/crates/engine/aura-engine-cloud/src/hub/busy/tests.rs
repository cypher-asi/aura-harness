use super::*;
use crate::hub::request::{chat_request, TurnAsk};
use aura_config::BoxdToken;
use aura_core_types::AgentId;
use axum::http::StatusCode;
use axum::routing::post;
use axum::{Json, Router};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::Arc;

#[tokio::test]
async fn recovery_reuses_the_busy_run_and_an_idle_node_starts_normally() {
    for busy in [usize::MAX, 0] {
        let (node, asked) = node(busy).await;
        let request = chat_request(AgentId::generate(), &TurnAsk::default());
        let (tx, mut rx) = mpsc::channel(8);
        let result = start_when_free(&node, &request, &tx, &CancellationToken::new(), true)
            .await
            .unwrap();
        assert_eq!(matches!(result, RunStart::Busy(_)), busy != 0);
        assert_eq!(asked.load(Ordering::SeqCst), 1);
        assert!(
            rx.try_recv().is_err(),
            "recovery does not enter the busy wait"
        );
    }
}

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
                    let body = serde_json::json!({"code": "agent_busy", "run_id": "r1"});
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
    let started = start_when_free(&node, &request, &tx, &CancellationToken::new(), false)
        .await
        .expect("started");
    assert_eq!(
        started,
        RunStart::Started(serde_json::json!({"run_id": "r2", "event_stream_url": "/stream/r2"})),
        "its own run, once the other turn ended"
    );
    assert_eq!(asked.load(Ordering::SeqCst), 3);
    assert_eq!(
        rx.try_recv().ok(),
        Some(RemoteEvent::Status(WAITING.into())),
        "said once"
    );
    while let Ok(event) = rx.try_recv() {
        assert!(matches!(event, RemoteEvent::Status(status) if status.starts_with(WAITING)));
    }
}

#[tokio::test]
async fn stopping_a_waiting_turn_starts_nothing() {
    let (node, asked) = node(usize::MAX).await;
    let request = chat_request(AgentId::new([1; 32]), &TurnAsk::default());
    let (tx, _rx) = mpsc::channel(8);
    let cancel = CancellationToken::new();
    let stopper = cancel.clone();
    tokio::spawn(async move {
        tokio::time::sleep(Duration::from_millis(100)).await;
        stopper.cancel();
    });
    let waited = start_when_free(&node, &request, &tx, &cancel, false).await;
    assert!(
        matches!(&waited, Err(CloudError::BadState { state, .. }) if state == "cancelled"),
        "{waited:?}"
    );
    let after = asked.load(Ordering::SeqCst);
    tokio::time::sleep(Duration::from_millis(100)).await;
    assert_eq!(asked.load(Ordering::SeqCst), after, "it stopped asking");
}

#[tokio::test]
async fn a_machine_that_stays_busy_fails_the_turn_after_its_own_limit() {
    let (node, asked) = node(usize::MAX).await;
    let request = chat_request(AgentId::new([1; 32]), &TurnAsk::default());
    let (tx, _rx) = mpsc::channel(8);
    let started = tokio::time::Instant::now();
    let waited = start_when_free(&node, &request, &tx, &CancellationToken::new(), false).await;
    assert!(
        matches!(waited, Err(CloudError::Timeout { after, .. }) if after == BUSY_LIMIT),
        "{waited:?}"
    );
    assert!(started.elapsed() >= BUSY_LIMIT, "it waited its limit");
    assert!(
        started.elapsed() < BUSY_LIMIT * 5,
        "and not much longer: {:?}",
        started.elapsed()
    );
    let after = asked.load(Ordering::SeqCst);
    tokio::time::sleep(Duration::from_millis(100)).await;
    assert_eq!(asked.load(Ordering::SeqCst), after, "it stopped asking");
}

#[tokio::test]
async fn a_turn_no_one_watches_does_not_wait_or_start() {
    let (node, asked) = node(usize::MAX).await;
    let request = chat_request(AgentId::new([1; 32]), &TurnAsk::default());
    let (tx, rx) = mpsc::channel(8);
    drop(rx);
    let waited = start_when_free(&node, &request, &tx, &CancellationToken::new(), false).await;
    assert!(
        matches!(&waited, Err(CloudError::BadState { state, .. }) if state == "no longer watched"),
        "{waited:?}"
    );
    assert_eq!(asked.load(Ordering::SeqCst), 1, "asked once, then stopped");
}
