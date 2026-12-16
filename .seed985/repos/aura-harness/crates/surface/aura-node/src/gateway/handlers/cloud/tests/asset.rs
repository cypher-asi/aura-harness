//! Private asset operations require the claimed node token and a pinned root.

use super::support::{call, claim, cloud_state, NODE_TOKEN};
use aura_engine_cloud::hub::node_client::{ASSET_JSON_LIMIT, ASSET_PATH};
use axum::http::StatusCode;
use serde_json::json;

#[tokio::test]
async fn asset_requires_node_token_and_pinned_workspace() {
    let dir = tempfile::tempdir().expect("tempdir");
    let state = cloud_state(dir.path());
    claim(&state);
    let request = json!({"op":"inspect", "path":"clip.mp4"});
    for token in [None, Some("mesh-token-for-tests-0123")] {
        let (status, _) = call(&state, "POST", ASSET_PATH, token, Some(request.clone())).await;
        assert_eq!(status, StatusCode::UNAUTHORIZED);
    }
    let (status, _) = call(&state, "POST", ASSET_PATH, Some(NODE_TOKEN), Some(request)).await;
    assert_eq!(status, StatusCode::CONFLICT);
    let oversized = json!({"op":"inspect", "path":"a".repeat(ASSET_JSON_LIMIT)});
    let (status, _) = call(
        &state,
        "POST",
        ASSET_PATH,
        Some(NODE_TOKEN),
        Some(oversized),
    )
    .await;
    assert_eq!(status, StatusCode::PAYLOAD_TOO_LARGE);
}

#[cfg(target_os = "linux")]
#[tokio::test]
async fn asset_client_reads_ignored_file_in_pinned_workspace() {
    use super::support::cloud_state_in;
    use crate::gateway::create_router;
    use aura_config::BoxdToken;
    use aura_engine_cloud::hub::node_client::NodeClient;
    use aura_exec_tools::assets::{Reply, Request};

    let dir = tempfile::tempdir().expect("tempdir");
    let ws = dir.path().join("workspace");
    std::fs::create_dir(&ws).expect("workspace");
    assert!(std::process::Command::new("git")
        .args(["init", "-q"])
        .current_dir(&ws)
        .status()
        .expect("git init")
        .success());
    std::fs::write(ws.join(".gitignore"), "*.mp4\n").expect("ignore");
    std::fs::write(ws.join("clip.mp4"), b"clip").expect("asset");
    let state = cloud_state_in(dir.path(), Some(ws));
    claim(&state);
    let app = create_router(state);
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0")
        .await
        .expect("bind");
    let base = format!("http://{}", listener.local_addr().expect("addr"));
    tokio::spawn(async move { axum::serve(listener, app).await });
    let client = NodeClient::new("n1", base, BoxdToken::new(NODE_TOKEN));
    let reply = client
        .asset(Request::Read {
            path: "clip.mp4".into(),
            offset: 0,
        })
        .await
        .expect("read");
    assert!(matches!(reply, Reply::Part { data } if data == "Y2xpcA=="));
}

#[tokio::test]
async fn asset_client_retries_throttling_but_never_follows_redirects() {
    use aura_config::BoxdToken;
    use aura_engine_cloud::hub::node_client::NodeClient;
    use aura_exec_tools::assets::{Reply, Request};
    use axum::{response::Redirect, routing::post, Router};
    use std::sync::atomic::{AtomicUsize, Ordering};
    use std::sync::Arc;

    let attempts = Arc::new(AtomicUsize::new(0));
    let count = attempts.clone();
    let app = Router::new()
        .route(
            ASSET_PATH,
            post(move || async move {
                use axum::response::IntoResponse;
                match count.fetch_add(1, Ordering::Relaxed) {
                    0 => StatusCode::TOO_MANY_REQUESTS.into_response(),
                    1 => axum::Json(Reply::Offset { offset: 4 }).into_response(),
                    _ => Redirect::temporary("/other").into_response(),
                }
            }),
        )
        .route(
            "/other",
            post(|| async { axum::Json(Reply::Offset { offset: 5 }) }),
        );
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let base = format!("http://{}", listener.local_addr().unwrap());
    tokio::spawn(async move { axum::serve(listener, app).await });
    let client = NodeClient::new("n1", base, BoxdToken::new(NODE_TOKEN));
    let request = || Request::Read {
        path: "clip.mp4".into(),
        offset: 0,
    };
    assert!(matches!(
        client.asset(request()).await,
        Ok(Reply::Offset { offset: 4 })
    ));
    assert!(client.asset(request()).await.is_err());
    assert_eq!(attempts.load(Ordering::Relaxed), 3);
}
