//! A node behind boxd's proxy: the proxy answers its own HTML 502 while
//! the node restarts, then passes calls through once it is up.

use super::*;
use crate::hub::request::{chat_request, TurnAsk};
use aura_config::BoxdToken;
use aura_core_types::AgentId;
use axum::http::StatusCode as Status;
use axum::response::IntoResponse;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::Arc;

/// boxd's proxy page for a node it can't reach.
const PROXY_PAGE: &str = "<!DOCTYPE html><html><head><title>aura-rus202-fa59 — boxd</title>\
    </head><body><h1>502 Bad Gateway</h1></body></html>";

/// A node that boxd's proxy can't reach for its first `down` calls of each
/// route (`/health` included), then answers; with how many calls `/v1/run`
/// and the session route got.
struct Node {
    client: NodeClient,
    runs: Arc<AtomicUsize>,
    sessions: Arc<AtomicUsize>,
}

async fn node_down_for(down: usize) -> Node {
    let seen = Arc::new(AtomicUsize::new(0));
    let runs = Arc::new(AtomicUsize::new(0));
    let sessions = Arc::new(AtomicUsize::new(0));
    let route = |count: Arc<AtomicUsize>, answer: serde_json::Value| {
        let seen = Arc::clone(&seen);
        move || {
            let (count, seen, answer) = (Arc::clone(&count), Arc::clone(&seen), answer.clone());
            async move {
                count.fetch_add(1, Ordering::SeqCst);
                if seen.fetch_add(1, Ordering::SeqCst) < down {
                    return (
                        Status::BAD_GATEWAY,
                        [("content-type", "text/html")],
                        PROXY_PAGE,
                    )
                        .into_response();
                }
                axum::Json(answer).into_response()
            }
        }
    };
    let app = axum::Router::new()
        .route(
            "/health",
            axum::routing::get(route(Arc::new(AtomicUsize::new(0)), serde_json::json!({}))),
        )
        .route(
            "/v1/run",
            axum::routing::post(route(
                Arc::clone(&runs),
                serde_json::json!({ "run_id": "run-1" }),
            )),
        )
        .route(
            "/v1/sync/session/{agent}",
            axum::routing::get(route(Arc::clone(&sessions), serde_json::Value::Null)),
        );
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0")
        .await
        .expect("bind");
    let base = format!("http://{}", listener.local_addr().expect("addr"));
    tokio::spawn(async move { axum::serve(listener, app).await });
    Node {
        client: NodeClient::new("aura-rus202-fa59", base, BoxdToken::new("t")),
        runs,
        sessions,
    }
}

fn run_request() -> aura_core_protocol::RuntimeRequest {
    chat_request(AgentId::generate(), &TurnAsk::default())
}

#[tokio::test]
async fn a_run_started_while_the_node_restarts_waits_for_it_and_starts() {
    let node = node_down_for(3).await;
    assert!(
        node.client.wait_ready(READY_TIMEOUT).await,
        "up after its restart"
    );
    let started = node
        .client
        .start_run(&run_request())
        .await
        .expect("started");
    assert!(matches!(started, super::super::RunStart::Started(_)));
    assert_eq!(node.runs.load(Ordering::SeqCst), 1, "asked once: it was up");
}

#[tokio::test]
async fn a_run_the_proxy_answers_with_a_502_is_started_on_a_retry() {
    let node = node_down_for(2).await;
    let started = node
        .client
        .start_run(&run_request())
        .await
        .expect("started");
    assert!(matches!(started, super::super::RunStart::Started(_)));
    assert!(node.runs.load(Ordering::SeqCst) >= 2, "tried again");
}

#[tokio::test]
async fn repeated_502s_fail_with_a_short_message_and_no_html() {
    let node = node_down_for(usize::MAX).await;
    let err = node
        .client
        .start_run(&run_request())
        .await
        .expect_err("never up");
    let said = err.to_string();
    assert_eq!(
        said,
        "node aura-rus202-fa59 run failed: boxd proxy returned 502 Bad Gateway (node not reachable)"
    );
    assert!(!said.contains('<'), "{said}");
    assert!(is_unreachable(&err));
    assert_eq!(
        node.runs.load(Ordering::SeqCst),
        RETRIES.len() + 1,
        "tried, then given up"
    );
}

#[tokio::test]
async fn copying_the_conversation_back_gets_the_same_handling() {
    let node = node_down_for(2).await;
    let agent = AgentId::generate();
    assert!(node.client.session(agent).await.expect("copied").is_none());
    assert!(node.sessions.load(Ordering::SeqCst) >= 2);

    let down = node_down_for(usize::MAX).await;
    let err = down.client.session(agent).await.expect_err("never up");
    assert_eq!(
        err.to_string(),
        "node aura-rus202-fa59 session failed: boxd proxy returned 502 Bad Gateway (node not reachable)"
    );
}

#[test]
fn an_html_page_never_reaches_the_message() {
    let said = failure_text("n", StatusCode::BAD_GATEWAY, PROXY_PAGE);
    assert_eq!(
        said,
        "boxd proxy returned 502 Bad Gateway (node not reachable)"
    );
    let other = failure_text("n", StatusCode::FORBIDDEN, "<html><body>no</body></html>");
    assert_eq!(
        other,
        "boxd proxy returned 403 Forbidden (an HTML page, not the node's answer)"
    );
    let json = failure_text("n", StatusCode::CONFLICT, "{\"code\":\"sealed\"}");
    assert_eq!(json, "409 Conflict: {\"code\":\"sealed\"}");
    assert_eq!(
        failure_text("n", StatusCode::SERVICE_UNAVAILABLE, ""),
        "503 Service Unavailable"
    );
}

#[test]
fn only_a_read_is_sent_again_after_a_gateway_timeout() {
    let err = |message: &str| CloudError::Node {
        node: "n".into(),
        op: "x",
        message: message.into(),
    };
    let timed_out = err("boxd proxy returned 504 Gateway Timeout (node not reachable)");
    assert!(may_retry(&timed_out, &Method::GET));
    assert!(
        !may_retry(&timed_out, &Method::POST),
        "it may have reached the node"
    );
    let bad_gateway = err("boxd proxy returned 502 Bad Gateway (node not reachable)");
    assert!(may_retry(&bad_gateway, &Method::POST), "it reached no node");
    assert!(!may_retry(&err("409 Conflict: sealed"), &Method::GET));
}
