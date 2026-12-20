//! Exercise the hub entry points against a loopback node, never the fleet API.
//!
//! The hub no longer asks a node to save: it carries a managed member's
//! checkpoint itself (`hub/checkpoint/carried.rs`, tested in
//! `hub/tests/managed_checkpoint.rs`). The node's save operation is still
//! part of the workspace API, so what its replies may and may not confirm
//! is checked here by asking for it directly ([`node_save`]).
use std::{sync::Arc, time::Duration};

use crate::hub::tests::{adopt_machine_info, answer_claims, hub, local_machine};
use crate::hub::CloudHub;
use crate::work_recovery::{WorkRequest, MAX_REPLY};
use crate::FakeProvider;
use aura_core_types::AgentId;
use aura_exec_tools::git_tool::checkpoint::{
    FailKind, Failed, Report, Restore, RestoreState, Saved,
};
use axum::{
    extract::Request,
    http::StatusCode,
    response::{IntoResponse, Response},
    Router,
};
use parking_lot::Mutex;
use serde_json::{json, Value};

const LIMIT: Duration = Duration::from_secs(3);

struct Fixture {
    hub: Arc<CloudHub>,
    agent: AgentId,
    calls: Arc<Mutex<Vec<Value>>>,
    fake: FakeProvider,
    baseline: Vec<String>,
    dir: tempfile::TempDir,
}

impl Fixture {
    async fn new(respond: impl Fn(&Value) -> Response + Send + Sync + 'static) -> Self {
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let origin = format!("http://{}", listener.local_addr().unwrap());
        let (mut hub, fake, dir) = hub();
        let agent = AgentId::new([7; 32]);
        let hex = agent.to_hex();
        let mut machine = local_machine("placed-node", &origin);
        machine
            .labels
            .insert(crate::names::LABEL_AGENT.into(), hex.clone());
        adopt_machine_info(&hub, &fake, (agent, dir.path(), None), machine).await;
        answer_claims(&fake, false);
        hub.fleet.claim(&hex, &[]).await.unwrap();
        let bearer = format!("Bearer {}", hub.fleet.node_token(&hex).unwrap().expose());
        Arc::get_mut(&mut hub).unwrap().managed =
            Some(Arc::new(crate::managed::runner_fixture(&dir, &origin)));
        let calls = Arc::new(Mutex::new(Vec::new()));
        let seen = Arc::clone(&calls);
        let respond = Arc::new(respond);
        let router = Router::new().fallback(move |req: Request| {
            let authorized = req
                .headers()
                .get("authorization")
                .and_then(|v| v.to_str().ok())
                == Some(&bearer);
            let seen = Arc::clone(&seen);
            let respond = Arc::clone(&respond);
            async move {
                assert!(authorized, "missing assigned node bearer");
                assert_eq!(req.method(), "POST");
                assert_eq!(req.uri().to_string(), "/v1/workspace/work");
                let bytes = axum::body::to_bytes(req.into_body(), 4096).await.unwrap();
                let body: Value = serde_json::from_slice(&bytes).unwrap();
                seen.lock().push(body.clone());
                respond(&body)
            }
        });
        tokio::spawn(async move { axum::serve(listener, router).await.unwrap() });
        let baseline = fake.calls();
        Self {
            hub,
            agent,
            calls,
            fake,
            baseline,
            dir,
        }
    }

    fn assert_requests(&self, expected: &[Value]) {
        assert_eq!(*self.calls.lock(), expected);
        assert_eq!(
            self.fake.calls(),
            self.baseline,
            "provider used after setup"
        );
    }
}

/// The node's own save of the fixture's member, asked over the workspace
/// API as a restore is.
async fn node_save(f: &Fixture, max_mb: u64, limit: Duration) -> Result<Saved, Failed> {
    let member = f.agent.to_hex();
    let operation = WorkRequest::Checkpoint {
        member: member.clone(),
        max_mb,
    };
    let asked = f
        .hub
        .managed_recovery(&member, "placed-node", operation, limit);
    match asked.await? {
        Report::Saved(saved) => Ok(saved),
        other => Err(Failed::new(FailKind::Other, format!("{other:?}"))),
    }
}

fn inspection(files: &[&str], commits: &[&str]) -> Response {
    axum::Json(json!({"result":"inspection", "uncommitted":files, "unpushed":commits}))
        .into_response()
}

fn recovery(report: &Report) -> Response {
    axum::Json(json!({"result":"recovery", "report": report})).into_response()
}

#[tokio::test]
async fn only_complete_inspections_report_clean_or_list_work() {
    for dirty in [false, true] {
        let f = Fixture::new(move |_| {
            if dirty {
                inspection(&[" M notes"], &["abc draft"])
            } else {
                inspection(&[], &[])
            }
        })
        .await;
        let work = f.hub.unsaved_work(f.agent, LIMIT).await.unwrap();
        assert!(work.checked, "{:?}", work.unchecked_why);
        assert_eq!(work.is_clean(), !dirty);
        if dirty {
            assert_eq!(work.uncommitted, [" M notes"]);
            assert_eq!(work.unpushed, ["abc draft"]);
        }
        f.assert_requests(&[json!({"operation":"inspect", "member":f.agent.to_hex()})]);
    }
}

#[tokio::test]
async fn recovery_requests_deliver_the_matching_reports() {
    let mut saved = Saved {
        branch: "main".into(),
        sha: "c".repeat(40),
        dirty: vec![" M notes".into()],
        ..Saved::default()
    };
    let restore = Restore::only(RestoreState::Restored, "restored fixture");
    let (s, r) = (saved.clone(), restore.clone());
    let f = Fixture::new(move |body| match body["operation"].as_str() {
        Some("checkpoint") => {
            let mut report = s.clone();
            report.refname = format!("refs/aura/wip/{}/main", body["member"].as_str().unwrap());
            recovery(&Report::Saved(report))
        }
        Some("restore") => recovery(&Report::Restore(r.clone())),
        _ => StatusCode::BAD_REQUEST.into_response(),
    })
    .await;
    saved.refname = format!("refs/aura/wip/{}/main", f.agent.to_hex());
    assert_eq!(node_save(&f, 42, LIMIT).await.unwrap(), saved);
    assert_eq!(f.hub.restore_work(f.agent, LIMIT).await, restore);
    let member = f.agent.to_hex();
    f.assert_requests(&[
        json!({"operation":"checkpoint", "member":member, "max_mb":42}),
        json!({"operation":"restore", "member":member}),
    ]);
}

#[tokio::test]
async fn checkpoint_failure_is_not_retried_over_exec() {
    let f = Fixture::new(|_| {
        recovery(&Report::Failed(Failed::new(
            FailKind::Auth,
            "remote denied checkpoint",
        )))
    })
    .await;
    let error = node_save(&f, 100, LIMIT).await.unwrap_err();
    assert_eq!(error.kind, FailKind::Auth);
    f.assert_requests(&[
        json!({"operation":"checkpoint", "member":f.agent.to_hex(), "max_mb":100}),
    ]);
}

#[tokio::test]
async fn unauthorized_unsupported_or_incomplete_replies_are_never_clean() {
    for (status, body, diagnostic) in [
        (StatusCode::FORBIDDEN, "node-secret".into(), "authorization"),
        (StatusCode::NOT_FOUND, "node-secret".into(), "unsupported"),
        (StatusCode::OK, "not json".into(), "malformed"),
        (
            StatusCode::OK,
            r#"{"result":"inspection","uncommitted":[]}"#.into(),
            "malformed",
        ),
        (StatusCode::OK, "x".repeat(MAX_REPLY + 1), "size"),
    ] {
        let f = Fixture::new(move |_| (status, body.clone()).into_response()).await;
        let work = f.hub.unsaved_work(f.agent, LIMIT).await.unwrap();
        assert!(!work.checked && !work.is_clean());
        let why = work.unchecked_why.unwrap();
        assert!(why.contains(diagnostic), "{why}");
        assert!(!why.contains("node-secret"));
        f.assert_requests(&[json!({"operation":"inspect", "member":f.agent.to_hex()})]);
    }
}

#[tokio::test]
async fn wrong_operation_neither_confirms_a_save_nor_restores() {
    let f = Fixture::new(|_| inspection(&[], &[])).await;
    assert!(node_save(&f, 12, LIMIT).await.is_err());
    assert_eq!(
        f.hub.restore_work(f.agent, LIMIT).await.state,
        RestoreState::Failed
    );
    let member = f.agent.to_hex();
    f.assert_requests(&[
        json!({"operation":"checkpoint", "member":member, "max_mb":12}),
        json!({"operation":"restore", "member":member}),
    ]);
}

#[tokio::test]
async fn a_stalled_checkpoint_is_unconfirmed_and_not_replayed() {
    let f = Fixture::new(|_| {
        let stalled = futures_util::stream::pending::<Result<axum::body::Bytes, std::io::Error>>();
        Response::new(axum::body::Body::from_stream(stalled))
    })
    .await;
    let result = node_save(&f, 99, Duration::from_secs(1));
    let error = tokio::time::timeout(LIMIT, result)
        .await
        .expect("caller deadline honored")
        .unwrap_err();
    assert!(error.message.contains("timed out"), "{}", error.message);
    f.assert_requests(&[json!({"operation":"checkpoint", "member":f.agent.to_hex(), "max_mb":99})]);
}

#[tokio::test]
async fn dirty_restore_refusal_preserves_the_nodes_report() {
    let refusal = Restore {
        files: vec!["unfinished.md".into()],
        ..Restore::only(RestoreState::RefusedDirty, "workspace has changes")
    };
    let reply = refusal.clone();
    let f = Fixture::new(move |_| recovery(&Report::Restore(reply.clone()))).await;
    assert_eq!(f.hub.restore_work(f.agent, LIMIT).await, refusal);
    f.assert_requests(&[json!({"operation":"restore", "member":f.agent.to_hex()})]);
}

#[tokio::test]
async fn kept_checkpoint_is_refused_without_waking_or_contacting_a_machine() {
    let f = Fixture::new(|_| inspection(&[], &[])).await;
    let error = f
        .hub
        .checkpoint_kept(&crate::hub::KeptCheckpoint {
            machine: "kept-node",
            into: f.agent,
            project_dir: f.dir.path(),
            max_mb: 100,
            timeout: LIMIT,
        })
        .await
        .expect_err("a kept machine has no active managed claim");
    assert!(error.message.contains("kept machine"), "{}", error.message);
    f.assert_requests(&[]);
}

#[tokio::test]
async fn old_nodes_and_missing_credentials_never_confirm_recovery() {
    for status in [StatusCode::NOT_FOUND, StatusCode::PRECONDITION_FAILED] {
        let f = Fixture::new(move |_| status.into_response()).await;
        assert!(node_save(&f, 42, LIMIT).await.is_err());
        assert_eq!(
            f.hub.restore_work(f.agent, LIMIT).await.state,
            RestoreState::Failed
        );
        let member = f.agent.to_hex();
        f.assert_requests(&[
            json!({"operation":"checkpoint", "member":member, "max_mb":42}),
            json!({"operation":"restore", "member":member}),
        ]);
    }
}

#[tokio::test]
async fn another_members_receipt_cannot_authorize_replacement() {
    let f = Fixture::new(|_| {
        recovery(&Report::Saved(Saved {
            sha: "a".repeat(40),
            branch: "main".into(),
            refname: "refs/aura/wip/abcd/main".into(),
            ..Saved::default()
        }))
    })
    .await;
    assert!(node_save(&f, 42, LIMIT).await.is_err());
}
