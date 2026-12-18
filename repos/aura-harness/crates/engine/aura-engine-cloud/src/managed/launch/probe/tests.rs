//! The probe against a stub node: it asks for this member's inspection
//! with the node token, passes on an inspection and fails on anything
//! else without quoting a token or private text.

use super::*;
use crate::work_recovery::WORK_PATH;
use aura_config::BoxdToken;
use aura_launch::wire::{Code, Phase};
use axum::{
    http::{HeaderMap, StatusCode},
    response::IntoResponse,
    routing::post,
    Json, Router,
};
use serde_json::{json, Value};
use tokio::sync::mpsc;

const TOKEN: &str = "f1xture-node-token-0123456789abcdef0123456789abcdef";
const MEMBER: &str = "bbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbb";

/// A node answering the work route with `status` and `body`, and the
/// bearer and request it was sent.
async fn node(
    status: StatusCode,
    body: Value,
) -> (NodeClient, mpsc::UnboundedReceiver<(String, Value)>) {
    let (tx, rx) = mpsc::unbounded_channel();
    let app = Router::new().route(
        WORK_PATH,
        post(
            move |headers: HeaderMap, Json(asked): Json<Value>| async move {
                let bearer = headers["authorization"].to_str().unwrap().to_owned();
                tx.send((bearer, asked)).unwrap();
                (status, Json(body)).into_response()
            },
        ),
    );
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let base = format!("http://{}", listener.local_addr().unwrap());
    tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });
    (
        NodeClient::new("aura-vm-1", base, BoxdToken::new(TOKEN)),
        rx,
    )
}

fn inspection() -> Value {
    json!({"result": "inspection", "uncommitted": [], "unpushed": []})
}

#[tokio::test]
async fn an_inspection_of_this_members_workspace_passes() {
    let (node, mut asked) = node(StatusCode::OK, inspection()).await;
    probe(&node, MEMBER).await.unwrap();
    let (bearer, body) = asked.try_recv().unwrap();
    assert_eq!(bearer, format!("Bearer {TOKEN}"));
    assert_eq!(body, json!({"operation": "inspect", "member": MEMBER}));
}

#[tokio::test]
async fn anything_but_an_inspection_is_a_shell_probe_failure() {
    let recovery = json!({"result": "recovery", "report": {"failed": "PRIVATE"}});
    for (status, body) in [
        (StatusCode::CONFLICT, json!({"error": "PRIVATE detail"})),
        (StatusCode::FORBIDDEN, json!({"error": "PRIVATE"})),
        (StatusCode::NOT_FOUND, json!({})),
        (StatusCode::OK, recovery),
        (StatusCode::OK, json!({"ok": true})),
    ] {
        let (node, _asked) = node(status, body).await;
        let error = probe(&node, MEMBER).await.unwrap_err();
        let CloudError::Launch(failure) = &error else {
            panic!("{status}: not a launch failure: {error:?}");
        };
        assert_eq!(failure.code, Code::ShellProbeFailed, "{status}");
        assert_eq!(failure.phase, Phase::Probe);
        assert!(
            failure.message.contains(PROBE_COMMAND),
            "{}",
            failure.message
        );
        for secret in [TOKEN, "PRIVATE", "Bearer"] {
            assert!(!failure.message.contains(secret), "{}", failure.message);
        }
    }
}

#[tokio::test]
async fn a_node_that_does_not_answer_fails_the_probe() {
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let base = format!("http://{}", listener.local_addr().unwrap());
    drop(listener);
    let node = NodeClient::new("aura-vm-1", base, BoxdToken::new(TOKEN));
    let error = probe(&node, MEMBER).await.unwrap_err();
    assert!(
        matches!(&error, CloudError::Launch(failure) if failure.code == Code::ShellProbeFailed),
        "{error:?}"
    );
}
