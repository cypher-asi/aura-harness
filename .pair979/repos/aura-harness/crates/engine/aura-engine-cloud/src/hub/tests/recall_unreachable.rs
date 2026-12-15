//! `/local` for an agent whose machine boxd's proxy can't reach: the
//! recall goes over boxd's exec API; with no route at all it refuses,
//! and only a confirmed move destroys the machine.

use super::*;
use crate::fleet::CLAIM_COMMAND;
use aura_core_protocol::cloud::{NodeClaim, NODE_PROTOCOL};
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};

/// A node domain where boxd's proxy answers 502 with its HTML page for
/// every call.
async fn proxy_502() -> String {
    use axum::http::StatusCode;
    use axum::response::{Html, IntoResponse};
    let app = axum::Router::new().fallback(|| async {
        (
            StatusCode::BAD_GATEWAY,
            Html("<!DOCTYPE html><html><body>502 Bad Gateway</body></html>"),
        )
            .into_response()
    });
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0")
        .await
        .expect("bind");
    let base = format!("http://{}", listener.local_addr().expect("addr"));
    tokio::spawn(async move { axum::serve(listener, app).await });
    base
}

fn exec_ok(stdout: impl Into<Vec<u8>>) -> crate::ExecOutput {
    crate::ExecOutput {
        exit_code: 0,
        stdout: stdout.into(),
        stderr: Vec::new(),
    }
}

fn refused() -> crate::ExecOutput {
    crate::ExecOutput {
        exit_code: 7,
        stdout: Vec::new(),
        stderr: b"curl: (7) Failed to connect to 127.0.0.1 port 8080".to_vec(),
    }
}

fn claimed(stdin: Option<&[u8]>) -> crate::ExecOutput {
    let claim: NodeClaim = serde_json::from_slice(stdin.unwrap_or_default()).expect("claim");
    let answer = serde_json::json!({
        "node_id": claim.node_id, "port": 8080, "sealed": 0,
        "protocol": NODE_PROTOCOL, "tools": [], "build": null,
    });
    exec_ok(serde_json::to_vec(&answer).expect("json"))
}

/// What the node answers on the machine's loopback, by method and path.
fn node_on_machine(command: &str, sealed: &AtomicBool) -> crate::ExecOutput {
    let answer = |body: serde_json::Value| exec_ok(format!("{body}\n200"));
    if command.contains("-X POST") && command.contains("/v1/sync/seal/") {
        sealed.store(true, Ordering::SeqCst);
        return answer(serde_json::json!({ "head_seq": 0 }));
    }
    if command.contains("/v1/sync/session/") {
        return answer(serde_json::Value::Null);
    }
    if command.contains("/v1/sync/traces") {
        return answer(serde_json::json!({ "runs": [], "next_since": 0 }));
    }
    if command.contains("/v1/workspace/patch") {
        return answer(serde_json::json!({ "base_commit": "", "patch": "", "files": [] }));
    }
    if command.contains("/head") {
        return answer(serde_json::json!({ "head_seq": 0 }));
    }
    answer(serde_json::json!([]))
}

/// A placed agent behind a proxy answering 502; its machine's shell
/// answers as `reachable` says. With how many loopback calls it took and
/// whether the agent was sealed through them.
async fn behind_a_broken_proxy(
    reachable: bool,
) -> (
    Arc<CloudHub>,
    FakeProvider,
    tempfile::TempDir,
    AgentId,
    Arc<AtomicUsize>,
    Arc<AtomicBool>,
) {
    let (hub, fake, dir) = hub();
    let loopback = Arc::new(AtomicUsize::new(0));
    let sealed = Arc::new(AtomicBool::new(false));
    let (calls, seal) = (Arc::clone(&loopback), Arc::clone(&sealed));
    fake.on_exec(Arc::new(move |_, command, stdin| {
        if command == CLAIM_COMMAND {
            return claimed(stdin);
        }
        let on_loopback = command.contains("127.0.0.1:8080");
        if !on_loopback {
            return crate::ExecOutput::default();
        }
        calls.fetch_add(1, Ordering::SeqCst);
        if !reachable {
            return refused();
        }
        if command.contains("/health") {
            return crate::ExecOutput::default();
        }
        // The token is on stdin, never on the command line.
        assert!(!command.contains("Bearer ") || command.contains("Bearer $t"));
        node_on_machine(command, &seal)
    }));
    let agent = AgentId::generate();
    let project = dir.path().join("project");
    std::fs::create_dir_all(&project).expect("mkdir");
    let base = proxy_502().await;
    adopt_machine_at(&hub, &fake, (agent, &project, None), &base).await;
    (hub, fake, dir, agent, loopback, sealed)
}

#[tokio::test]
async fn a_recall_through_a_proxy_answering_502_goes_over_boxd_exec() {
    let (hub, fake, _dir, agent, loopback, sealed) = behind_a_broken_proxy(true).await;
    hub.recall(agent, "returned to local", &BootReporter::none())
        .await
        .expect("the recall goes on over exec");
    assert!(sealed.load(Ordering::SeqCst), "sealed on the machine");
    assert!(
        loopback.load(Ordering::SeqCst) >= 3,
        "seal, record, session..."
    );
    assert!(!hub.is_placed(agent), "local now");
    assert!(
        fake.machine("aura-sc01-0101").is_none(),
        "its machine is gone"
    );
}

#[tokio::test]
async fn with_no_route_the_recall_refuses_and_keeps_the_machine() {
    let (hub, fake, _dir, agent, _loopback, _sealed) = behind_a_broken_proxy(false).await;
    let err = hub
        .recall(agent, "returned to local", &BootReporter::none())
        .await
        .expect_err("nothing reaches the node");
    let CloudError::Unreachable { machine, lost, .. } = &err else {
        panic!("not unreachable: {err}");
    };
    assert_eq!(machine, "aura-sc01-0101");
    assert!(lost.contains("uncommitted work"), "{lost}");
    assert!(lost.contains("pushed is safe"), "{lost}");
    assert!(hub.is_placed(agent), "still placed");
    assert!(
        fake.machine("aura-sc01-0101").is_some(),
        "nothing destroyed"
    );
}

#[tokio::test]
async fn a_confirmed_move_destroys_the_machine_and_keeps_the_record() {
    let (hub, fake, _dir, agent, _loopback, _sealed) = behind_a_broken_proxy(false).await;
    let store = Arc::clone(test_support::store(&hub));
    let mut prev = None;
    for seq in 1..=3 {
        let tx = aura_core_types::Transaction::new_chained(
            agent,
            aura_core_types::TransactionType::UserPrompt,
            format!("p{seq}").into_bytes(),
            prev.as_ref(),
        );
        prev = Some(tx.hash);
        let entry = aura_core_types::RecordEntry::builder(seq, tx).build();
        store
            .append_entry_direct(agent, seq, &entry)
            .expect("append");
    }
    let head = store.get_head_seq(agent).expect("head");
    assert_eq!(head, 3);
    assert!(hub
        .recall(agent, "local", &BootReporter::none())
        .await
        .is_err());

    let outcome = hub
        .recall_anyway(
            agent,
            "moved anyway",
            MachineEnd::Destroy,
            &BootReporter::none(),
        )
        .await
        .expect("moved");
    assert!(
        outcome.patch.describe().contains("lost"),
        "{}",
        outcome.patch.describe()
    );
    assert!(!hub.is_placed(agent));
    assert!(
        fake.machine("aura-sc01-0101").is_none(),
        "destroyed once confirmed"
    );
    assert_eq!(
        store.get_head_seq(agent).expect("head"),
        head,
        "its record is kept, so the same agent can go to the cloud again"
    );
}

#[tokio::test]
async fn a_destroyed_machine_leaves_the_same_agent_free_to_go_to_the_cloud_again() {
    let (hub, fake, dir, agent, _loopback, _sealed) = behind_a_broken_proxy(false).await;
    hub.recall_anyway(
        agent,
        "destroyed",
        MachineEnd::Destroy,
        &BootReporter::none(),
    )
    .await
    .expect("destroyed");
    assert!(
        fake.machine_names().is_empty(),
        "{:?}",
        fake.machine_names()
    );

    let project = dir.path().join("project");
    let request = PlaceRequest {
        agent,
        ..request_in(&project)
    };
    let placed = hub.place(request, &BootReporter::none()).await;
    assert!(
        !matches!(&placed, Err(CloudError::AlreadyHasMachine { .. })),
        "no machine of the agent is left to block a fresh one: {placed:?}"
    );
    assert!(
        fake.calls().iter().any(|call| call.starts_with("Create")),
        "a fresh machine is asked for: {:?}",
        fake.calls()
    );
}
