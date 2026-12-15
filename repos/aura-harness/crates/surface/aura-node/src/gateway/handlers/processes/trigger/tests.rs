use super::*;
use crate::config::NodeConfig;
use crate::gateway::{create_router, session::prepare_chat_session, RouterStateConfig};
use aura_core_protocol::cloud::{NodeClaim, NodeRole};
use aura_store_db::{NewProcess, ProcessStore, RocksStore};
use axum::http::{HeaderValue, Request};
use serde_json::json;
use tower::util::ServiceExt;

const JWT: &str = "test.gateway.signature";
const MODEL: &str = "aura-claude-haiku-4-5";

fn claim() -> NodeClaim {
    NodeClaim {
        node_id: "aura-vm-0123abcd4567ef890123456789abcdef".into(),
        owner: Some("0123abcd".into()),
        role: Some(NodeRole::Agent),
        expires_in_secs: Some(60),
        node_token: "node-for-tests".into(),
        mesh_token: "mesh-for-tests".into(),
        plans: Vec::new(),
        seal: Vec::new(),
        git: None,
        public_url: None,
        vault_env: Vec::new(),
    }
}

fn headers() -> HeaderMap {
    let mut headers = HeaderMap::new();
    headers.insert(
        AUTHORIZATION,
        HeaderValue::from_static("Bearer node-for-tests"),
    );
    headers.insert(GATEWAY_TOKEN, HeaderValue::from_static(JWT));
    headers
}

fn node(enabled: bool) -> Arc<CloudNode> {
    CloudNode::new(&NodeConfig {
        cloud_node: enabled,
        ..Default::default()
    })
}

fn probe() -> ProcessRecord {
    let now = chrono::Utc::now();
    ProcessRecord {
        id: uuid::Uuid::new_v4().to_string(),
        name: format!("readiness-{}", uuid::Uuid::new_v4()),
        prompt: PROMPT.into(),
        cron: "0 0 1 1 *".into(),
        config: Some([("model".into(), json!(MODEL))].into_iter().collect()),
        enabled: false,
        description: None,
        created_at: now,
        updated_at: now,
        last_run_at: None,
        next_run_at: None,
    }
}

#[test]
fn only_a_live_managed_agent_bearer_can_authorize_a_probe() {
    let local = node(false);
    local.apply_claim(claim(), 8080);
    let cloud = node(true);
    let check = |node: &CloudNode| request(node, &headers(), &probe()).err();
    assert_eq!(check(&local), Some(StatusCode::FORBIDDEN));
    assert_eq!(check(&cloud), Some(StatusCode::SERVICE_UNAVAILABLE));
    for role in [None, Some(NodeRole::Runner), Some(NodeRole::Provider)] {
        cloud.apply_claim(NodeClaim { role, ..claim() }, 8080);
        assert_eq!(check(&cloud), Some(StatusCode::FORBIDDEN));
    }
    for node_id in [
        "aura-agent-legacy",
        "aura-vm-bad",
        "aura-vm-0123abcd4567ef890123456789abcdeF",
    ] {
        let mut grant = claim();
        grant.node_id = node_id.into();
        cloud.apply_claim(grant, 8080);
        assert_eq!(check(&cloud), Some(StatusCode::FORBIDDEN));
    }
    for expires_in_secs in [None, Some(0)] {
        cloud.apply_claim(
            NodeClaim {
                expires_in_secs,
                ..claim()
            },
            8080,
        );
        assert!(check(&cloud).is_some());
    }
    let mut grant = claim();
    grant.owner = Some("deadbeef".into());
    cloud.apply_claim(grant, 8080);
    assert_eq!(check(&cloud), Some(StatusCode::FORBIDDEN));
}

#[test]
fn a_gateway_jwt_cannot_replace_node_authentication() {
    let cloud = node(true);
    cloud.apply_claim(claim(), 8080);
    let mut wrong = headers();
    wrong.insert(AUTHORIZATION, HeaderValue::from_static("Bearer wrong"));
    assert_eq!(
        request(&cloud, &wrong, &probe()).err(),
        Some(StatusCode::UNAUTHORIZED)
    );
    wrong.remove(AUTHORIZATION);
    assert_eq!(
        request(&cloud, &wrong, &probe()).err(),
        Some(StatusCode::UNAUTHORIZED)
    );
}

#[test]
fn ambiguous_or_malformed_credentials_are_not_a_fallback_to_ordinary_runs() {
    let cloud = node(true);
    cloud.apply_claim(claim(), 8080);
    for key in ["authorization", GATEWAY_TOKEN] {
        let mut ambiguous = headers();
        ambiguous.append(key, ambiguous[key].clone());
        assert_eq!(
            request(&cloud, &ambiguous, &probe()).err(),
            Some(StatusCode::BAD_REQUEST)
        );
    }
    for value in [
        "",
        " ",
        "a.b",
        "a.b.",
        "a..c",
        "a.b.c.d",
        "Bearer a.b.c",
        "a.b.c,x.y.z",
        "a. b.c",
    ] {
        let mut invalid = headers();
        invalid.insert(GATEWAY_TOKEN, HeaderValue::from_static(value));
        assert_eq!(
            request(&cloud, &invalid, &probe()).err(),
            Some(StatusCode::BAD_REQUEST)
        );
    }
    let mut same = headers();
    same.insert(
        AUTHORIZATION,
        HeaderValue::from_static("Bearer test.gateway.signature"),
    );
    let mut grant = claim();
    grant.node_token = JWT.into();
    cloud.apply_claim(grant, 8080);
    assert_eq!(
        request(&cloud, &same, &probe()).err(),
        Some(StatusCode::FORBIDDEN)
    );
}

#[test]
fn only_the_exact_disabled_probe_with_an_explicit_gateway_model_qualifies() {
    let cloud = node(true);
    cloud.apply_claim(claim(), 8080);
    let denied = |task: &ProcessRecord| {
        assert_eq!(
            request(&cloud, &headers(), task).err(),
            Some(StatusCode::FORBIDDEN)
        );
    };
    denied(&ProcessRecord {
        enabled: true,
        ..probe()
    });
    denied(&ProcessRecord {
        config: None,
        ..probe()
    });
    denied(&ProcessRecord {
        prompt: format!("{PROMPT} "),
        ..probe()
    });
    for name in [
        "daily",
        "readiness-",
        "readiness-test",
        "readiness-00000000000000000000000000000000",
    ] {
        denied(&ProcessRecord {
            name: name.into(),
            ..probe()
        });
    }
}

#[test]
fn prefixed_or_ambiguous_models_are_not_gateway_selections() {
    let cloud = node(true);
    cloud.apply_claim(claim(), 8080);
    let mut task = probe();
    for model in [
        "",
        " ",
        "local/qwen",
        "claude/opus",
        "chatgpt/gpt",
        "openrouter/vendor/model",
        " local/qwen",
        "LOCAL/qwen",
        "aura-gpt-5-4 ",
    ] {
        task.config
            .as_mut()
            .unwrap()
            .insert("model".into(), json!(model));
        assert_eq!(
            request(&cloud, &headers(), &task).err(),
            Some(StatusCode::FORBIDDEN)
        );
    }
}

#[test]
fn absence_of_the_header_never_reuses_a_bearer_or_config_credential() {
    let local = node(false);
    let mut task = probe();
    task.enabled = true;
    task.config = Some(
        serde_json::from_value(json!({
            "model": "local/qwen", "auth_jwt": JWT
        }))
        .unwrap(),
    );
    let mut ordinary = headers();
    ordinary.remove(GATEWAY_TOKEN);
    let chat = request(&local, &ordinary, &task).unwrap();
    assert!(chat.auth_jwt.is_none());
    assert_eq!(chat.model.id.as_deref(), Some("local/qwen"));
    task.config = None;
    let default = request(&local, &ordinary, &task).unwrap();
    assert_eq!(default.model.id, Some(default_model_id()));
    assert!(default.auth_jwt.is_none());
}

fn managed_state(dir: &std::path::Path) -> RouterState {
    std::fs::create_dir_all(dir.join("workspaces")).unwrap();
    let store = Arc::new(RocksStore::open(dir.join("db"), false).unwrap());
    let process_store = Arc::new(ProcessStore::new(store.db_handle().clone()));
    let provider = Arc::new(aura_model::MockProvider::simple_response("READY"));
    let scheduler = Arc::new(aura_engine::scheduler::Scheduler::new(
        store.clone(),
        provider.clone(),
        vec![],
        vec![],
        dir.join("workspaces"),
        None,
    ));
    let state = RouterState::new(RouterStateConfig {
        store,
        scheduler,
        provider,
        config: NodeConfig {
            cloud_node: true,
            data_dir: dir.to_owned(),
            ..Default::default()
        },
        tool_config: Default::default(),
        catalog: Arc::new(aura_exec_tools::ToolCatalog::new()),
        domain_api: None,
        automaton_controller: None,
        automaton_bridge: None,
        memory_manager: None,
        skill_manager: None,
        secrets_vault: None,
        process_store: Some(process_store),
        trigger_registrar: None,
        router_url: None,
    });
    state.cloud.apply_claim(claim(), 8080);
    state
}

#[tokio::test]
async fn gateway_auth_is_confined_to_the_disposable_chat_session() {
    let dir = tempfile::tempdir().unwrap();
    let state = managed_state(dir.path());
    let task = probe();
    let chat = request(&state.cloud, &headers(), &task).unwrap();
    let ctx = context(&state, chat.auth_jwt.is_some());
    assert!(ctx.auth_token.is_none() && ctx.hub_calls.is_none());
    assert!(ctx.sessions.is_none() && ctx.aura_os_server_url.is_none());
    assert!(!Arc::ptr_eq(&ctx.chat_runs, &state.chat_runs));
    assert!(!Arc::ptr_eq(
        ctx.scheduler.identity_registry(),
        state.scheduler.identity_registry()
    ));
    let session = prepare_chat_session(chat, &ctx).await.unwrap();
    assert_eq!(session.model, MODEL);
    assert!(session.auth_token.as_deref() == Some(JWT));
    let ordinary = context(&state, false);
    assert!(Arc::ptr_eq(&ordinary.chat_runs, &state.chat_runs));
    let next = request(&state.cloud, &HeaderMap::new(), &task).unwrap();
    assert!(next.auth_jwt.is_none());
    assert!(!safe_error(&format!("unauthorized: {JWT}")).contains(JWT));
    assert_eq!(safe_error(&format!("{JWT}: text")), "readiness task failed");
}

fn stored_probe(store: &ProcessStore, enabled: bool) -> ProcessRecord {
    let task = probe();
    store
        .create(NewProcess {
            name: task.name,
            description: None,
            cron: task.cron,
            prompt: task.prompt,
            config: task.config,
            enabled,
        })
        .unwrap()
}

async fn post(state: &RouterState, id: &str, expected: StatusCode) -> String {
    let mut req = Request::post(format!("/v1/processes/{id}/trigger"))
        .body(axum::body::Body::empty())
        .unwrap();
    *req.headers_mut() = headers();
    let response = create_router(state.clone()).oneshot(req).await.unwrap();
    assert_eq!(response.status(), expected);
    let body = axum::body::to_bytes(response.into_body(), 4096)
        .await
        .unwrap();
    let text = String::from_utf8(body.to_vec()).unwrap();
    assert!(!text.contains(JWT));
    text
}

#[tokio::test]
async fn rejected_trigger_does_not_start_a_run_or_reflect_the_header() {
    let dir = tempfile::tempdir().unwrap();
    let state = managed_state(dir.path());
    let store = state.process_store.as_ref().unwrap();
    let process = stored_probe(store, true);
    post(&state, &process.id, StatusCode::FORBIDDEN).await;
    assert!(store.list_runs(&process.id).unwrap().is_empty());
    let stored = store.get(&process.id).unwrap().unwrap();
    assert!(stored.last_run_at.is_none());
    assert!(!serde_json::to_string(&stored).unwrap().contains(JWT));
}

#[tokio::test]
async fn accepted_probe_runs_privately_and_stores_no_credential_or_output() {
    use aura_store_db::ProcessRunStatus;
    use std::time::Duration;

    let dir = tempfile::tempdir().unwrap();
    let state = managed_state(dir.path());
    let store = state.process_store.as_ref().unwrap();
    let process = stored_probe(store, false);
    let body = post(&state, &process.id, StatusCode::ACCEPTED).await;
    assert!(!body.contains("event_stream_url"));
    assert!(state.chat_runs.is_empty());
    let run = tokio::time::timeout(Duration::from_secs(10), async {
        loop {
            let run = store.list_runs(&process.id).unwrap().remove(0);
            if run.status != ProcessRunStatus::Running {
                return run;
            }
            tokio::time::sleep(Duration::from_millis(10)).await;
        }
    })
    .await
    .unwrap();
    assert_eq!(run.status, ProcessRunStatus::Success);
    assert!(run.summary.is_none() && run.error.is_none());
    let stored = store.get(&process.id).unwrap().unwrap();
    assert_eq!(stored.config, process.config);
    assert!(!serde_json::to_string(&stored).unwrap().contains(JWT));
}
