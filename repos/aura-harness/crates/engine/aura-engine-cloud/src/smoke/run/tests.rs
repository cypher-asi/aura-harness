//! Use the managed launch router and require the currently claimed token.
//! Public health stays green even when the private route refuses the hub.
use super::*;
use crate::managed::fixture::{launch_provider, serve};
use aura_launch::fake::{FakeBackend, BASE};
use aura_launch::wire::NodeToken;
use axum::http::{HeaderMap, StatusCode};
use axum::{routing::get, Json, Router};
use serde_json::json;
use std::sync::atomic::{AtomicUsize, Ordering::SeqCst};

fn node_router(
    backend: &FakeBackend,
    agent: AgentId,
    count: Arc<AtomicUsize>,
    refuse_after_wake: bool,
) -> Router {
    let node = backend.node.clone();
    Router::new()
        .route(
            "/health",
            get(|headers: HeaderMap| async move {
                assert!(!headers.contains_key("authorization"));
                Json(json!({"status":"ok"}))
            }),
        )
        .route(
            &format!("/agents/{}/head", agent.to_hex()),
            get(move |headers: HeaderMap| async move {
                let bearer = headers["authorization"].to_str().unwrap();
                let raw = bearer.strip_prefix("Bearer ").unwrap();
                let token = NodeToken::try_from(raw.to_owned()).unwrap();
                let read = count.fetch_add(1, SeqCst);
                let script = node.script();
                assert_eq!(script.claims.len(), read + 1);
                assert_eq!(script.claims[read].1, token.hash().to_hex());
                if read == 1 && refuse_after_wake {
                    Err(StatusCode::UNAUTHORIZED)
                } else {
                    Ok(Json(json!({"head_seq":0})))
                }
            }),
        )
}

async fn exercise(refuse_after_wake: bool) {
    let backend = Arc::new(FakeBackend::default());
    let dir = tempfile::tempdir().unwrap();
    let mut provider = launch_provider(&dir, backend.router());
    let agent = AgentId::new([0xaa; 32]);
    let slot = provider
        .bootstrap(BASE, &agent.to_hex(), "0123abcd", "desktop", None)
        .await
        .unwrap();
    let reads = Arc::new(AtomicUsize::new(0));
    let router = node_router(&backend, agent, reads.clone(), refuse_after_wake);
    provider.health_origin = Some(serve(router));
    let mut steps = Vec::new();
    let result = lifecycle(
        &provider,
        &slot.machine,
        agent,
        slot.node_token,
        &mut |name, _| steps.push(name),
    )
    .await;
    assert_eq!(reads.load(SeqCst), 2);
    let claims = backend.node.script().claims.clone();
    assert_eq!(claims.len(), 2);
    assert_ne!(claims[0].1, claims[1].1);
    if refuse_after_wake {
        let Err(failure) = result else {
            panic!("public health alone must not pass a smoke check")
        };
        let error = clean_up(&provider, BASE, failure).await;
        assert!(error.to_string().contains("authenticated head after wake"));
        assert!(error.to_string().contains("401"));
        assert!(!steps.contains(&"reclaim and authenticated head"));
        assert!(matches!(
            error,
            SmokeError::AfterLaunch { cleaned: true, .. }
        ));
    } else {
        assert!(result.is_ok());
        assert!(steps.contains(&"reclaim and authenticated head"));
    }
    assert!(backend.provider.state().vms.is_empty());
}

#[tokio::test]
async fn smoke_requires_a_fresh_authenticated_read_after_wake() {
    exercise(false).await;
    exercise(true).await;
}
