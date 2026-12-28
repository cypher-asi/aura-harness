//! The service can reject an out-of-date revision without performing a switch.
//! Exercise the HTTP error decoder and the inventory and account fences together.
use super::*;
use crate::managed::model::REVISION;
use axum::http::StatusCode;
use serde_json::Value;

fn service(reason: &'static str, keep_refusing: bool) -> (String, UnboundedReceiver<Value>) {
    let (tx, calls) = tokio::sync::mpsc::unbounded_channel();
    let router = Router::new().route(
        "/v1/cloud/vms",
        post(move |Json(body): Json<Value>| async move {
            assert_eq!(body["action"], "model");
            let route = &body["route"];
            tx.send(route.clone()).unwrap();
            if route["revision"] == 0 || keep_refusing {
                return (
                    StatusCode::FORBIDDEN,
                    Json(json!({"error":{
                        "code":"VM_MODEL_DENIED","launch_code":"MODEL_ACCESS","model_reason":reason
                    }})),
                );
            }
            (StatusCode::OK, Json(json!({"revision":5,"ok":true})))
        }),
    );
    (crate::managed::fixture::serve(router), calls)
}

async fn run(
    reason: &'static str,
    account: &str,
    keep_refusing: bool,
) -> (CloudResult<u64>, Vec<Value>) {
    let (hub, _unused, fake, dir) = managed_hub();
    let agent = AgentId::new([1; 32]);
    adopt_sleeping(&hub, &fake, agent, [agent]).await;
    let awake = hub.fleet.ensure_awake(&agent.to_hex()).await.unwrap();
    let generation = &awake.machine.labels["aura.generation"];
    let tag = blake3::hash(format!("{generation}:{account}").as_bytes()).to_hex();
    fake.set_labels(
        &awake.machine.name,
        &[
            (REVISION.into(), "4".into()),
            ("aura.model_nonce".into(), "b".repeat(64)),
            ("aura.plan".into(), "chatgpt".into()),
            ("aura.plan_binding".into(), tag.to_string()),
        ]
        .into(),
    )
    .await
    .unwrap();
    let (origin, mut calls) = service(reason, keep_refusing);
    let provider = crate::managed::runner_fixture(&dir, &origin);
    let owner = provider.model_owner(&awake).unwrap();
    let plan = json!({"provider":"chatgpt","account_id":"first","access_token":"synthetic"});
    let result = hub
        .authorize_awake(&provider, &owner, awake, Some(&plan))
        .await;
    let routes: Vec<_> = std::iter::from_fn(|| calls.try_recv().ok()).collect();
    assert!(routes.iter().all(|r| r["plan"] == plan));
    hub.shutdown();
    (
        result.map(|(token, next)| {
            assert!(token.is_none());
            next
        }),
        routes,
    )
}

#[tokio::test]
async fn stale_same_account_grant_is_reconciled_before_a_single_turn() {
    let (answer, routes) = run("revision_changed", "first", false).await;
    assert_eq!(answer.unwrap(), 5);
    assert_eq!(routes.len(), 2);
    assert_eq!(routes[0]["revision"], 0);
    assert_eq!(routes[1]["revision"], 4);
}

#[tokio::test]
async fn a_different_account_or_an_uncertain_update_is_never_reselected() {
    for (reason, account) in [
        ("revision_changed", "second"),
        ("node_update", "first"),
        ("plan_switch", "first"),
        ("allocation", "first"),
        ("unknown", "first"),
    ] {
        let (answer, routes) = run(reason, account, false).await;
        assert!(answer.is_err());
        assert_eq!(routes.len(), 1);
    }
    let (answer, routes) = run("revision_changed", "first", true).await;
    assert!(answer.is_err());
    assert_eq!(routes.len(), 2);
}
