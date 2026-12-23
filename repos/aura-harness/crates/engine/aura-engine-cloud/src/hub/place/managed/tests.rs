use super::*;
use crate::hub::tests::{project_repo, request_in, test_commit, test_git};
use crate::{snapshots::AuraBinary, FakeProvider, VmProvider};
use axum::{routing::post, Json, Router};
use serde_json::json;
use tokio::sync::mpsc::UnboundedReceiver;

async fn managed_hub() -> (
    Arc<CloudHub>,
    UnboundedReceiver<(serde_json::Value, Option<crate::MachineStatus>)>,
    tokio::task::JoinHandle<()>,
    FakeProvider,
    tempfile::TempDir,
) {
    let fake = FakeProvider::new();
    crate::hub::tests::answer_claims(&fake, false);
    let observed = fake.clone();
    let (tx, calls) = tokio::sync::mpsc::unbounded_channel();
    let app = Router::new().route(
        "/v1/cloud/vms",
        post(move |Json(body): Json<serde_json::Value>| async move {
            let machine = observed.machine(body["name"].as_str().unwrap()).unwrap();
            let expected = body["route"]["revision"].as_u64().unwrap();
            let plan = !body["route"]["plan"].is_null();
            tx.send((body, Some(machine.status.clone()))).unwrap();
            if revision(&machine).unwrap() > expected {
                return Json(json!({"error":"stale"}));
            }
            if plan {
                return Json(json!({"revision":expected,"ok":true}));
            }
            Json(json!({"revision":expected + 1,"token":"only.gateway.grant","expires_in":600}))
        }),
    );
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let origin = format!("http://{}", listener.local_addr().unwrap());
    let server = tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });
    let dir = tempfile::tempdir().unwrap();
    let store = aura_store_db::RocksStore::open(dir.path().join("db"), false).unwrap();
    let mut hub = CloudHub::new(
        aura_config::CloudConfig::defaults(),
        Arc::new(store),
        dir.path().join("cloud"),
        Arc::new(fake.clone()),
        AuraBinary::Installed,
    )
    .unwrap();
    let provider = crate::managed::runner_fixture(&dir, &origin);
    Arc::get_mut(&mut hub).unwrap().managed = Some(Arc::new(provider));
    (hub, calls, server, fake, dir)
}

async fn adopt_sleeping(
    hub: &CloudHub,
    fake: &FakeProvider,
    agent: AgentId,
    agents: impl IntoIterator<Item = AgentId>,
) {
    let mut spec = crate::NewMachine::named("aura-re36-3f9c");
    let owner = aura_core_auth::Owner::Zid {
        user_id: "test".into(),
    };
    spec.labels
        .insert(names::LABEL_OWNER.into(), names::owner_tag(&owner));
    spec.labels.insert("aura.plan".into(), "claude".into());
    spec.labels
        .insert(names::LABEL_AGENT.into(), agent.to_hex());
    spec.labels.insert("aura.generation".into(), "a".repeat(64));
    fake.create(&spec, &MachineOrigin::Fresh).await.unwrap();
    fake.hibernate(&spec.name).await.unwrap();
    for id in agents {
        hub.fleet
            .adopt(&id.to_hex(), "0://a", "p", &spec.name, ("", vec![]), None)
            .await
            .unwrap();
    }
}

#[tokio::test]
async fn active_transfer_blocks_wake_and_model_grant() {
    let (hub, calls, server, fake, _dir) = managed_hub().await;
    let agent = AgentId::new([1; 32]);
    adopt_sleeping(&hub, &fake, agent, [agent]).await;
    let transfer = hub.begin_transfer(agent).unwrap();
    let error = hub
        .managed_model_token(agent, "aura-claude-opus-4-7")
        .await
        .unwrap_err();
    assert!(error.to_string().contains("agent is already moving"));
    assert!(fake.calls_matching("Wake(").is_empty());
    assert!(calls.is_empty());
    assert!(hub.lock_transfer(agent).is_err());
    drop(transfer);
    assert!(hub.lock_transfer(agent).is_ok());
    server.abort();
}

#[tokio::test]
async fn failed_wake_prevents_a_model_grant() {
    let (hub, calls, server, fake, _dir) = managed_hub().await;
    let agent = AgentId::new([1; 32]);
    adopt_sleeping(&hub, &fake, agent, [agent]).await;
    fake.destroy("aura-re36-3f9c").await.unwrap();
    refused(
        hub.managed_model_token(agent, "aura-claude-opus-4-7")
            .await
            .unwrap_err(),
        ModelRouteError::Wake,
    );
    assert_eq!(fake.calls_matching("Wake(").len(), 1);
    assert!(calls.is_empty());
    server.abort();
}

#[tokio::test]
async fn managed_grant_requires_the_bound_agent_and_an_explicit_gateway_route() {
    let (hub, mut calls, server, fake, _dir) = managed_hub().await;
    let agent = AgentId::new([1; 32]);
    let other = AgentId::new([2; 32]);
    let gateway = "aura-claude-opus-4-7";
    assert!(hub.managed_model_token(agent, gateway).await.is_err());
    adopt_sleeping(&hub, &fake, agent, [agent, other]).await;
    refused(
        hub.managed_model_token(other, gateway).await.unwrap_err(),
        ModelRouteError::Binding,
    );
    for model in ["gate", "claude/claude-opus-4-7", "chatgpt/gpt-5"] {
        assert!(hub.managed_model_token(agent, model).await.is_err());
    }
    assert!(calls.is_empty());
    assert!(fake.calls_matching("Wake(").is_empty());
    let (token, authorized) = hub.managed_model_token(agent, gateway).await.unwrap();
    assert_eq!(token.unwrap().expose(), "only.gateway.grant");
    assert_eq!(authorized, 1);
    let (call, status) = calls.try_recv().unwrap();
    assert_eq!(status, Some(crate::MachineStatus::Running));
    let (_, authorized) = hub.managed_model_token(agent, gateway).await.unwrap();
    assert_eq!(authorized, 2);
    assert_eq!(fake.calls_matching("Wake(").len(), 1);
    assert_eq!(call["agent"], agent.to_hex());
    assert_eq!(
        call["route"],
        json!({"kind":"select","revision":0,"plan":null})
    );
    assert_eq!(calls.try_recv().unwrap().0["route"]["revision"], 1);
    let current = hub.fleet.view(&agent.to_hex()).unwrap();
    assert_eq!(revision(&current.machine).unwrap(), 2);
    hub.fleet.record_model_revision(&current, 3).unwrap();
    refused(
        hub.fleet.record_model_revision(&current, 2).unwrap_err(),
        ModelRouteError::Revision,
    );
    server.abort();
}

#[tokio::test]
async fn stale_selection_refreshes_for_next_turn_without_retrying() {
    let (hub, mut calls, server, fake, _dir) = managed_hub().await;
    let agent = AgentId::new([1; 32]);
    adopt_sleeping(&hub, &fake, agent, [agent]).await;
    let name = hub.fleet.view(&agent.to_hex()).unwrap().machine.name;
    fake.set_labels(&name, &[("aura.model_revision".into(), "4".into())].into())
        .await
        .unwrap();
    let model = "aura-claude-opus-4-7";
    let error = hub.managed_model_token(agent, model).await.unwrap_err();
    refused(error, ModelRouteError::Selection);
    assert_eq!(calls.try_recv().unwrap().0["route"]["revision"], 0);
    assert!(calls.is_empty());
    let (token, authorized) = hub.managed_model_token(agent, model).await.unwrap();
    assert!(token.is_some());
    assert_eq!(authorized, 5);
    assert_eq!(calls.try_recv().unwrap().0["route"]["revision"], 4);
    server.abort();
}

#[tokio::test]
async fn interrupted_revision_read_recovers_before_next_explicit_selection() {
    let (hub, mut calls, server, fake, _dir) = managed_hub().await;
    let agent = AgentId::new([1; 32]);
    adopt_sleeping(&hub, &fake, agent, [agent]).await;
    let awake = hub.fleet.ensure_awake(&agent.to_hex()).await.unwrap();
    fake.set_labels(
        &awake.machine.name,
        &[("aura.model_revision".into(), "4".into())].into(),
    )
    .await
    .unwrap();
    fake.timeout_next_get();
    let model = "aura-claude-opus-4-7";
    let error = hub.managed_model_token(agent, model).await.unwrap_err();
    refused(error, ModelRouteError::Selection);
    assert_eq!(calls.try_recv().unwrap().0["route"]["revision"], 0);
    assert!(calls.is_empty());
    let next = hub.managed_model_token(agent, model).await;
    assert_eq!(calls.try_recv().unwrap().0["route"]["revision"], 4);
    assert_eq!(next.unwrap().1, 5);
    assert!(calls.is_empty());
    server.abort();
}

#[tokio::test]
async fn revision_read_stops_after_one_retry_and_never_retries_denial() {
    let (hub, calls, server, fake, _dir) = managed_hub().await;
    let agent = AgentId::new([1; 32]);
    adopt_sleeping(&hub, &fake, agent, [agent]).await;
    let awake = hub.fleet.ensure_awake(&agent.to_hex()).await.unwrap();
    let reads = || fake.calls_matching("Get(").len();
    let start = reads();
    fake.refuse("GetVm");
    hub.fleet.refresh_model_revision(&awake).await;
    assert_eq!(reads(), start + 2);
    fake.allow("GetVm");
    fake.deny_machine(&awake.machine.name);
    hub.fleet.refresh_model_revision(&awake).await;
    assert_eq!(reads(), start + 3);
    assert!(calls.is_empty());
    server.abort();
}

#[tokio::test]
async fn revision_retry_cannot_adopt_a_replacement_or_overwrite_local_progress() {
    let (hub, _calls, server, fake, _dir) = managed_hub().await;
    let agent = AgentId::new([1; 32]);
    adopt_sleeping(&hub, &fake, agent, [agent]).await;
    let awake = hub.fleet.ensure_awake(&agent.to_hex()).await.unwrap();
    let current = || revision(&hub.fleet.view(&agent.to_hex()).unwrap().machine).unwrap();
    for (generation, expected) in [("b", 0), ("a", 2)] {
        let labels = [
            ("aura.generation".into(), generation.repeat(64)),
            ("aura.model_revision".into(), "4".into()),
        ]
        .into();
        fake.set_labels(&awake.machine.name, &labels).await.unwrap();
        if expected != 0 {
            hub.fleet.record_model_revision(&awake, expected).unwrap();
        }
        fake.timeout_next_get();
        hub.fleet.refresh_model_revision(&awake).await;
        assert_eq!(current(), expected);
    }
    server.abort();
}

#[tokio::test]
async fn plan_selection_always_sends_access_even_at_same_revision() {
    let (hub, mut calls, server, fake, _dir) = managed_hub().await;
    let agent = AgentId::new([1; 32]);
    adopt_sleeping(&hub, &fake, agent, [agent]).await;
    let awake = hub.fleet.ensure_awake(&agent.to_hex()).await.unwrap();
    let provider = hub.managed.as_ref().unwrap();
    let plan = json!({"provider":"chatgpt","access_token":"access","account_id":"id"});
    for _ in 0..2 {
        let (next, token) = provider
            .select_model(&awake.machine, 0, Some(plan.clone()))
            .await
            .unwrap();
        assert_eq!(next, 0);
        assert!(token.is_none());
        assert_eq!(
            calls.try_recv().unwrap().0["route"],
            json!({"kind":"select","revision":0,"plan":plan})
        );
    }
    server.abort();
}

#[tokio::test]
async fn managed_member_uses_a_fresh_slot_and_only_the_published_target() {
    let root = tempfile::tempdir().unwrap();
    let origin = root.path().join("origin");
    let repo = root.path().join("project");
    project_repo(&origin, None);
    let published = test_git(&origin, &["rev-parse", "HEAD"]);
    project_repo(&repo, Some(origin.to_str().unwrap()));
    test_commit(&repo, "local", "unpublished");
    let mut request = request_in(&repo);
    request.model = Some("chatgpt/gpt-6.3-astra".into());
    request.clean = true;
    request.owner = aura_core_auth::Owner::Zid {
        user_id: "fixture".into(),
    };
    let hex = request.agent.to_hex();
    let owner = names::owner_tag(&request.owner);
    let prepared = prepare(
        &request,
        &hex,
        &owner,
        "0123456789ab",
        &BootReporter::none(),
    )
    .await
    .unwrap();
    assert_eq!(prepared.bundle.unwrap().commit, published);
    let p = prepared.provision;
    assert_eq!(p.model, request.model);
    assert_eq!(p.origin, MachineOrigin::Fresh);
    assert!(p.name.starts_with("aura-vm-"));
    assert!(p.secrets.is_empty() && p.plans.is_empty() && p.vault_env.is_empty());
    assert!(p.git.is_none() && p.repo_secret.is_none() && p.update_to.is_none());
}

#[tokio::test]
async fn an_unresolved_model_fails_before_preparing_history() {
    let repo = tempfile::tempdir().unwrap();
    let mut request = request_in(repo.path());
    request.owner = aura_core_auth::Owner::Zid {
        user_id: "fixture".into(),
    };
    request.model = Some(String::new());
    let result = prepare(
        &request,
        &request.agent.to_hex(),
        &names::owner_tag(&request.owner),
        "0123456789ab",
        &BootReporter::none(),
    )
    .await;
    assert!(matches!(result, Err(CloudError::Auth(why))
        if why.contains("/login") && why.contains("/model")));
}

#[tokio::test]
async fn boot_names_the_selected_model_route() {
    for (model, route) in [
        ("chatgpt/gpt-6.3-astra", "ChatGPT plan"),
        ("claude/claude-opus-4-7", "Claude plan"),
        ("aura-claude-opus-4-7", "Gateway"),
    ] {
        let (boot, mut events) = BootReporter::channel();
        report_route(Some(model), &boot).await.unwrap();
        assert!(std::iter::from_fn(|| events.try_recv().ok()).any(|event| {
            matches!(event, crate::BootEvent::Fact { key, value }
                if key == "plans" && value.contains(route) && value.contains(model))
        }));
    }
}

#[tokio::test]
async fn unpublished_clean_member_skips_plans_and_snapshot_then_fails_repo() {
    use crate::{BootEvent, StageState};
    let repo = tempfile::tempdir().unwrap();
    project_repo(repo.path(), None);
    let mut request = request_in(repo.path());
    request.clean = true;
    request.owner = aura_core_auth::Owner::Zid {
        user_id: "fixture".into(),
    };
    let (boot, mut events) = BootReporter::channel();
    let result = prepare(
        &request,
        &request.agent.to_hex(),
        &names::owner_tag(&request.owner),
        "0123456789ab",
        &boot,
    )
    .await;
    assert!(
        matches!(result, Err(CloudError::Repo { message, .. }) if message.contains("publish the branch first"))
    );
    let stages: Vec<_> = std::iter::from_fn(|| events.try_recv().ok())
        .filter_map(|event| match event {
            BootEvent::Stage { stage, state } => Some((stage, state)),
            _ => None,
        })
        .collect();
    assert!(matches!(stages.as_slice(), [
        (BootStage::Plans, StageState::Skipped(_)),
        (BootStage::Snapshot, StageState::Skipped(_)),
        (BootStage::Repo, StageState::Started),
        (BootStage::Repo, StageState::Failed(message))
    ] if message.contains("publish the branch first")));
}

fn refused(error: CloudError, expected: ModelRouteError) {
    let text = error.to_string();
    assert!(
        matches!(error, CloudError::ModelRoute(reason) if reason == expected),
        "{text}"
    );
    assert!(text.contains("file recovery"));
    assert!(!text.contains("sign-in") && !text.contains("private"));
}

#[tokio::test]
async fn revision_commit_reports_the_failed_check_without_writing() {
    let (hub, calls, server, fake, _dir) = managed_hub().await;
    let agent = AgentId::new([1; 32]);
    adopt_sleeping(&hub, &fake, agent, [agent]).await;
    let hex = agent.to_hex();
    let sleeping = hub.fleet.view(&hex).unwrap();
    let check = |before: &MachineView, reason| {
        refused(
            hub.fleet.record_model_revision(before, 1).unwrap_err(),
            reason,
        );
        assert_eq!(revision(&hub.fleet.view(&hex).unwrap().machine).unwrap(), 0);
    };
    check(&sleeping, ModelRouteError::NotAwake);
    let awake = hub.fleet.ensure_awake(&hex).await.unwrap();
    for (label, value, reason) in [
        ("aura.agent", "private", ModelRouteError::Binding),
        ("aura.owner", "private", ModelRouteError::Ownership),
        ("aura.generation", "private", ModelRouteError::Allocation),
        ("aura.model_revision", "private", ModelRouteError::Revision),
        ("aura.model_revision", "2", ModelRouteError::Revision),
    ] {
        let mut before = awake.clone();
        before.machine.labels.insert(label.into(), value.into());
        check(&before, reason);
        if reason == ModelRouteError::Ownership {
            refused(
                hub.managed
                    .as_ref()
                    .unwrap()
                    .model_owner(&before)
                    .unwrap_err(),
                reason,
            );
        }
    }
    assert!(calls.is_empty());
    server.abort();
}

#[test]
fn operation_errors_hide_remote_details_but_preserve_auth() {
    for reason in [ModelRouteError::Wake, ModelRouteError::Selection] {
        let err = CloudError::Transport {
            endpoint: "private".into(),
            message: "private".into(),
        };
        refused(route_failure(err, reason), reason);
        let auth = route_failure(CloudError::Auth("expired".into()), reason);
        assert_eq!(auth.to_string(), "boxd sign-in failed: expired");
        assert!(matches!(
            route_failure(CloudError::FreshSignInRequired("model"), reason),
            CloudError::FreshSignInRequired("model")
        ));
    }
}
