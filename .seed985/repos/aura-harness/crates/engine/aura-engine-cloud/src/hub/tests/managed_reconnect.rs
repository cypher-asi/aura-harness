//! Exercise the managed dispatch with a trapping fake provider and a local
//! API double. No snapshot, VM, queue mutation or direct node request.
use super::{hub, BootReporter, CloudHub};
use crate::github::RepoRef;
use crate::managed::runner_fixture;
use crate::queue_runner::runner_name;
use aura_config::QueueRunnerConfig;
use aura_exec_merge_queue::lease::LeaseRecord;
use aura_exec_merge_queue::runner::RunnerApi;
use axum::{extract::Request, http::StatusCode, response::IntoResponse, Json, Router};
use chrono::{Duration, Utc};
use serde_json::{json, Value};
use std::sync::Arc;

fn grant() -> Value {
    let name = runner_name("o/r");
    json!({
        "identity_id":"test", "tenant_user_id":"account-1", "scope":"queue-incumbent-v1", "instance_id":"vm-42",
        "repository":"o/r", "repository_id":12, "target":"main",
        "machine":{"name":name,"domain":"ignored.invalid","status":"running","labels":{"aura.user":"account-1","aura.role":"queue-runner","aura.managed":"fleet-v1"},"region":"test"},
        "lease":{"owner":format!("runner:{name}"),"epoch":7,"expires_at":Utc::now()+Duration::minutes(3)},
        "expires_at":Utc::now()+Duration::minutes(5),"token":"fixture-grant"
    })
}

fn page() -> Value {
    json!({"entries":[],"older":0,"owner":format!("runner:{}",runner_name("o/r")),"repository_id":12})
}

async fn fixture(
    hub: &mut Arc<CloudHub>,
    dir: &tempfile::TempDir,
    grant: Value,
    page: Value,
) -> tokio::sync::mpsc::UnboundedReceiver<String> {
    let (tx, rx) = tokio::sync::mpsc::unbounded_channel();
    let app = Router::new().fallback(move |req: Request| {
        let route = format!("{} {}",req.method(),req.uri());
        tx.send(route.clone()).unwrap();
        let grant = grant.clone();
        let page = page.clone();
        async move {
            match route.as_str() {
                "POST /v1/cloud/fleet/runner/reconnect" if !grant.is_null() => {
                    assert_eq!(req.headers()["authorization"],"Bearer fixture-zid");
                    let bytes = axum::body::to_bytes(req.into_body(),1024).await.unwrap();
                    assert_eq!(serde_json::from_slice::<Value>(&bytes).unwrap(),json!({"name":runner_name("o/r"),"repository":"o/r","repository_id":12,"target":"main"}));
                    Json(grant).into_response()
                }
                "GET /v1/cloud/fleet/runner/v1/queue/page?finished=0" => {
                    assert_eq!(req.headers()["authorization"],"Bearer fixture-grant");
                    Json(page).into_response()
                }
                _ => StatusCode::NOT_FOUND.into_response(),
            }
        }
    });
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let origin = format!("http://{}", listener.local_addr().unwrap());
    Arc::get_mut(hub).unwrap().managed = Some(Arc::new(runner_fixture(dir, &origin)));
    tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });
    rx
}

fn pin(hub: &CloudHub) -> RepoRef {
    let repo = RepoRef {
        owner: "o".into(),
        name: "r".into(),
    };
    let hash = |text: &str| blake3::hash(text.as_bytes()).to_hex().to_string();
    let dir = hub
        .home
        .join("repo-bindings")
        .join(hash(&hub.placements.lock().install));
    std::fs::create_dir_all(&dir).unwrap();
    let binding = json!({"id":12,"canonical":repo});
    std::fs::write(
        dir.join(format!("{}.json", hash("o/r"))),
        binding.to_string(),
    )
    .unwrap();
    repo
}

#[tokio::test]
async fn missing_pin_refuses_before_contacting_the_fleet() {
    let (mut hub, fake, dir) = hub();
    let repo = RepoRef {
        owner: "o".into(),
        name: "r".into(),
    };
    let calls = fixture(&mut hub, &dir, grant(), page()).await;
    let config = QueueRunnerConfig::default();
    let boot = BootReporter::none();
    assert!(hub
        .start_queue_runner(&repo, "main", &config, &boot)
        .await
        .is_err());
    assert!(calls.is_empty());
    assert!(fake.calls().is_empty());
}

#[tokio::test]
async fn only_an_exact_live_record_permits_linking() {
    let (mut hub, fake, dir) = hub();
    let repo = pin(&hub);
    let grant = grant();
    let mut lease: LeaseRecord = serde_json::from_value(grant["lease"].clone()).unwrap();
    let mut calls = fixture(&mut hub, &dir, grant, page()).await;
    let config = QueueRunnerConfig::default();
    let boot = BootReporter::none();
    let started = hub
        .start_queue_runner(&repo, "main", &config, &boot)
        .await
        .unwrap();
    assert_eq!(started.machine.id, "vm-42");
    assert!(hub.verify_incumbent(&started, None).is_err());
    hub.verify_incumbent(&started, Some(&lease)).unwrap();
    // Renewal under the same owner and epoch still requires fresh evidence.
    lease.expires_at += Duration::seconds(30);
    assert!(hub.verify_incumbent(&started, Some(&lease)).is_err());
    lease.expires_at -= Duration::seconds(30);
    lease.epoch += 1;
    assert!(hub.verify_incumbent(&started, Some(&lease)).is_err());
    lease.epoch -= 1;
    lease.owner = "local".into();
    assert!(hub.verify_incumbent(&started, Some(&lease)).is_err());
    assert!(started.client.start(&started.spec).await.is_err());
    assert!(started.client.restart().await.is_err());
    assert!(started.client.release().await.is_err());
    assert!(started.client.handoff(vec![]).await.is_err());
    assert!(hub
        .recycle_queue_runner(&started.machine.name, (&repo, "main"), &config, &boot)
        .await
        .is_err());
    assert_eq!(
        calls.try_recv().unwrap(),
        "POST /v1/cloud/fleet/runner/reconnect"
    );
    assert_eq!(
        calls.try_recv().unwrap(),
        "GET /v1/cloud/fleet/runner/v1/queue/page?finished=0"
    );
    assert!(calls.is_empty());
    assert!(fake.calls().is_empty());
}

#[tokio::test]
async fn unsupported_or_inconsistent_evidence_never_falls_back() {
    let (mut hub, fake, dir) = hub();
    let repo = pin(&hub);
    for (grant, page, count) in refusal_cases() {
        let calls = fixture(&mut hub, &dir, grant, page).await;
        assert!(hub
            .start_queue_runner(
                &repo,
                "main",
                &QueueRunnerConfig::default(),
                &BootReporter::none()
            )
            .await
            .is_err());
        assert_eq!(calls.len(), count);
        assert!(fake.calls().is_empty());
    }
}

fn refusal_cases() -> Vec<(Value, Value, usize)> {
    let mut cases = vec![(Value::Null, page(), 1), (json!({}), page(), 1)];
    for (key, value) in [
        ("/identity_id", json!("other")),
        ("/machine/labels/aura.user", json!("other")),
        ("/machine/labels/aura.role", json!("agent")),
        ("/machine/labels/aura.managed", json!("unknown")),
        ("/instance_id", json!("")),
        ("/scope", json!("agent")),
        ("/machine/name", json!("another")),
        ("/machine/status", json!("hibernated")),
        ("/repository_id", json!(13)),
        ("/target", json!("dev")),
        ("/token", json!(" ")),
        ("/lease/owner", json!("another")),
        ("/lease/epoch", json!(0)),
        (
            "/lease/expires_at",
            json!(Utc::now() - Duration::seconds(1)),
        ),
        ("/expires_at", json!(Utc::now() - Duration::seconds(1))),
    ] {
        let mut bad = grant();
        *bad.pointer_mut(key).unwrap() = value;
        cases.push((bad, page(), 1));
    }
    for (key, value) in [
        ("owner", json!("another")),
        ("repository_id", Value::Null),
        ("drained", json!(true)),
    ] {
        let mut bad = page();
        bad[key] = value;
        cases.push((grant(), bad, 2));
    }
    cases
}
