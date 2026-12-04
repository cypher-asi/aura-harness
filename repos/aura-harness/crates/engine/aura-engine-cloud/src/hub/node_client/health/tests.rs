use super::*;
use aura_config::BoxdToken;

/// A node at a local address answering `/health` with `answer`.
async fn node_answering(answer: serde_json::Value) -> NodeClient {
    let app = axum::Router::new().route(
        "/health",
        axum::routing::get(move || {
            let answer = answer.clone();
            async move { axum::Json(answer) }
        }),
    );
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0")
        .await
        .expect("bind");
    let base = format!("http://{}", listener.local_addr().expect("addr"));
    tokio::spawn(async move { axum::serve(listener, app).await });
    NodeClient::new("aura-queue-8ca31cee", base, BoxdToken::new("t"))
}

#[tokio::test]
async fn a_node_names_its_build_and_when_it_started() {
    let client = node_answering(serde_json::json!({
        "status": "ok",
        "version": "0.1.0",
        "git_sha": "0cc721d3a1e4",
        "build": "a1e413fe0cc721d3",
        "started_at": "2026-12-04T05:01:02Z",
        "uptime_secs": 3600,
        "machine_booted_at": "2026-12-04T05:00:40Z",
        "safe_workspace": true,
    }))
    .await;
    let health = client.health().await.expect("health");
    assert_eq!(
        health,
        NodeHealth {
            version: Some("0.1.0".into()),
            git_sha: Some("0cc721d3a1e4".into()),
            build: Some("a1e413fe0cc721d3".into()),
            started_at: Some("2026-12-04T05:01:02Z".into()),
            uptime_secs: Some(3600),
            machine_booted_at: Some("2026-12-04T05:00:40Z".into()),
        }
    );
}

#[tokio::test]
async fn an_older_node_without_the_fields_reads_as_unknown() {
    let client = node_answering(serde_json::json!({
        "status": "ok",
        "version": "0.1.0",
        "git_sha": null,
        "run_command_enabled": true,
    }))
    .await;
    let health = client.health().await.expect("health");
    assert_eq!(
        health,
        NodeHealth {
            version: Some("0.1.0".into()),
            ..NodeHealth::default()
        }
    );
}

#[tokio::test]
async fn a_node_that_doesnt_answer_fails_once() {
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0")
        .await
        .expect("bind");
    let base = format!("http://{}", listener.local_addr().expect("addr"));
    drop(listener);
    let client = NodeClient::new("aura-queue-8ca31cee", base, BoxdToken::new("t"));
    let error = client.health().await.expect_err("nothing listens");
    assert!(error.to_string().contains("health"), "{error}");
}
