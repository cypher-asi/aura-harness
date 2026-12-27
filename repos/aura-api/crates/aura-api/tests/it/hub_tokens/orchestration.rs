//! In-process HTTP, including proof verification, grants, tenant and fleet
//! selection and the guest receipt. No device token is used after delegation.
mod recovery;

use super::{bearer, dpop, hub_token, now, send, Hub, World, HUB_ORIGIN, USER};
use crate::support::{test_router, test_state, FakeAccounts, HubParts};
use aura_api::auth::{AuthError, Identity, SignIn, ZosUserId};
use aura_api::cloud_hubs::{
    fake::FakeBoxd, machine_name, CloudHubs, MakeState, Making, Makings, MemoryMakings, Step,
};
use aura_api::github::{fake::FakeGithub, GithubLink};
use aura_api::hub_auth::{scopes, HubGrants};
use aura_db::{Tenant, Uuid};
use axum::http::StatusCode;
use serde_json::{json, Value};
use std::sync::Arc;
use std::time::Duration;

const FOLLOW: &str = "/v1/hub/cloud/runner";
const ENABLE: &str = "/v1/hub/grants/orchestrate";
const DEVICE: &str = "fixture-device";

struct Device;
#[async_trait::async_trait]
impl Identity for Device {
    async fn user(&self, token: &str) -> Result<ZosUserId, AuthError> {
        ZosUserId::new(USER)
            .filter(|_| token == DEVICE)
            .ok_or(AuthError::Refused)
    }

    async fn sign_in(&self, token: &str) -> Result<SignIn, AuthError> {
        Ok(SignIn {
            user: self.user(token).await?,
            session_id: Some("device".into()),
            authenticated_at: Some(now()),
        })
    }
}

struct Setup {
    world: World,
    tenant: Tenant,
    hub: Hub,
    boxd: FakeBoxd,
    makings: Arc<MemoryMakings>,
    launches: Arc<dyn aura_api::launches::LaunchStores>,
}

fn runner() -> String {
    let digest = blake3::hash(b"aura-repo:acme/app").to_hex();
    format!("aura-queue-{}-c0ffee00", &digest[..8])
}

async fn setup() -> Setup {
    let tenant = Tenant {
        org_id: Uuid::now_v7(),
        user_id: Uuid::now_v7(),
    };
    let accounts = Arc::new(FakeAccounts::default());
    accounts.tenants.lock().unwrap().insert(USER.into(), tenant);
    let github = crate::github::service(&FakeGithub::default());
    let (boxd, makings, cloud) = cloud(tenant);
    let launches = cloud.launches.clone();
    let parts = HubParts {
        grants: Arc::default(),
        signs: true,
        origin: None,
        cloud: Some(Arc::new(cloud)),
        github: Some(github.clone()),
    };
    let state = test_state(Box::new(Device), accounts, None, 4096, &parts, None, None);
    state
        .github_links
        .put(
            tenant,
            &GithubLink {
                github_user_id: 7,
                login: "octo".into(),
                linked_at_ms: 123,
                repos: vec![],
            },
        )
        .await
        .unwrap();
    let world = World {
        app: test_router(state),
        grants: parts.grants,
        fresh: DEVICE.into(),
    };
    let hub = register(&world, &makings, tenant).await;
    install(&boxd, &github, tenant);
    Setup {
        world,
        tenant,
        hub,
        boxd,
        makings,
        launches,
    }
}

fn cloud(tenant: Tenant) -> (FakeBoxd, Arc<MemoryMakings>, CloudHubs) {
    let machine = machine_name(tenant.user_id);
    let boxd = FakeBoxd::new();
    let mut vm = FakeBoxd::holder(&machine);
    vm.labels = [
        ("aura.role".into(), "hub".into()),
        ("aura.user".into(), tenant.user_id.to_string()),
    ]
    .into();
    boxd.put_machine(vm);
    let makings = Arc::new(MemoryMakings::default());
    let roster = json!({(USER): {(runner()): {
        "aura.role":"queue-runner","aura.queue-v1":"11:7:main","aura.snapshot":"clean"
    }}});
    let cloud = CloudHubs {
        slots: Some(aura_api::config::Secret::new(roster.to_string())),
        boxd: Arc::new(boxd.clone()),
        makings: makings.clone(),
        launches: Arc::new(aura_api::launches::MakingsLaunches::new(makings.clone())),
        recovery: Default::default(),
        coordinator_slots: true,
        api_origin: HUB_ORIGIN.into(),
        clock: Arc::new(|| 1_800_000_000_000),
        budget: Duration::from_secs(5),
    };
    (boxd, makings, cloud)
}

async fn register(world: &World, makings: &MemoryMakings, tenant: Tenant) -> Hub {
    let machine = machine_name(tenant.user_id);
    let registration = json!({"kind":"cloud","state":"active","machine":machine,
        "domain":format!("{machine}.boxd.sh"),"wire_version":1});
    let (status, made) = send(
        &world.app,
        "POST",
        "/v1/hub",
        &bearer(DEVICE),
        &registration,
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{made}");
    let hub = Hub::new(8, made["hub"]["hub_id"].clone());
    let mut making = Making::start(machine, None, 1_800_000_000_000);
    making.state = MakeState::Ready;
    making.step = Step::Done;
    making.hub_id = Some(serde_json::from_value(hub.hub_id.clone()).unwrap());
    makings.put(tenant, &making).await.unwrap();
    let body = json!({"hub_id":hub.hub_id,"public_key":hub.jwk()});
    let (status, _) = send(&world.app, "POST", "/v1/hub/grants", &bearer(DEVICE), &body).await;
    assert_eq!(status, StatusCode::OK);
    hub
}

fn install(boxd: &FakeBoxd, github: &aura_api::github::GithubService, tenant: Tenant) {
    let mut runner_vm = FakeBoxd::holder(&runner());
    runner_vm.labels = serde_json::from_value(json!({
        "aura.role":"queue-runner","aura.queue-v1":"11:7:main","aura.snapshot":"clean",
        "aura.user":tenant.user_id,"aura.managed":"fleet-v1","aura.release":"b".repeat(64),
        "aura.build":"a".repeat(16)
    }))
    .unwrap();
    boxd.put_machine(runner_vm);
    let receipt = json!({"exp":now()+600,"identity":USER,"tenant":tenant.user_id,"name":runner(),
        "instance_id":"fake:2","process_id":"1".repeat(64),"release":"b".repeat(64),
        "repository":"acme/app","repository_id":11,"target":"main","github_id":7,"linked_at_ms":123});
    let sealed = github
        .sealer
        .seal("managed-runner-install-v1", &receipt)
        .unwrap();
    boxd.state().stdins.push((
        "cat > /var/lib/aura/runner.receipt".into(),
        sealed.into_bytes(),
    ));
    boxd.state().queue_reply = Some(json!({
        "name":runner(),"instance_id":"fake:2","process_id":"1".repeat(64),"build":"a".repeat(16),
        "repository":"acme/app","repository_id":11,"target":"main","node_token":"hidden",
        "lease":{"owner":format!("runner:{}", runner()),"epoch":26,"expires_at":"2030-01-01T00:00:00Z"},
        "result":{"owner":format!("runner:{}", runner()),"repository_id":11,"entries":[]}
    }).to_string());
}

fn request(action: &str) -> Value {
    let mut body =
        json!({"action":action, "repository":"acme/app","repository_id":11,"target":"main"});
    if !matches!(action, "probe" | "prepare") {
        body["instance_id"] = json!("fake:2");
        body["process_id"] = json!("1".repeat(64));
        body["epoch"] = json!(26);
    }
    body
}

impl Setup {
    async fn follow(&self, token: &str, body: &Value) -> (StatusCode, Value) {
        let headers = dpop(&self.hub, token, "POST", FOLLOW);
        send(&self.world.app, "POST", FOLLOW, &headers, body).await
    }

    async fn enable(&self) -> String {
        let body = json!({"hub_id":self.hub.hub_id,"public_key":self.hub.jwk()});
        let (status, answer) = send(&self.world.app, "POST", ENABLE, &bearer(DEVICE), &body).await;
        assert_eq!(status, StatusCode::OK, "{answer}");
        let scopes = answer["grant"]["scopes"].as_array().unwrap();
        for scope in [scopes::AGENT_LAUNCH, scopes::RUNNER_FOLLOW] {
            assert!(scopes.contains(&json!(scope)));
        }
        hub_token(&self.world, &self.hub).await
    }
}

#[tokio::test]
async fn a_device_can_upgrade_the_key_from_extension_and_cannot_revive_it() {
    use aura_hub_client::{GrantView, Jwk};

    let s = setup().await;
    let app = &s.world.app;
    let path = format!("/v1/hub/grants/{}", s.hub.hub_id.as_str().unwrap());
    let extend = format!("{path}/extend");
    let headers = bearer(DEVICE);
    let (status, response) = send(app, "POST", &extend, &headers, &Value::Null).await;
    assert_eq!(status, StatusCode::OK, "{response}");
    let initial: GrantView = serde_json::from_value(response["grant"].clone()).unwrap();
    let key: Jwk = serde_json::from_value(response["grant"]["public_key"].clone()).unwrap();
    assert_eq!(initial.user, USER);
    assert!(!initial
        .scopes
        .iter()
        .any(|scope| scope == scopes::RUNNER_FOLLOW));
    let request = json!({"hub_id":initial.hub_id, "public_key":key});
    let (status, response) = send(app, "POST", ENABLE, &headers, &request).await;
    assert_eq!(status, StatusCode::OK, "{response}");
    assert_eq!(response["grant"]["public_key"], json!(key));
    let enabled: GrantView = serde_json::from_value(response["grant"].clone()).unwrap();
    assert_eq!(enabled.jkt, initial.jkt);
    for scope in [scopes::GITHUB, scopes::AGENT_LAUNCH, scopes::RUNNER_FOLLOW] {
        assert!(enabled.scopes.iter().any(|s| s == scope));
    }
    let (_, repeated) = send(app, "POST", &extend, &headers, &Value::Null).await;
    assert_eq!(repeated["grant"], response["grant"]);
    let (status, _) = send(app, "DELETE", &path, &headers, &Value::Null).await;
    assert_eq!(status, StatusCode::NO_CONTENT);
    for (route, body) in [(extend.as_str(), Value::Null), (ENABLE, request)] {
        let (status, _) = send(app, "POST", route, &headers, &body).await;
        assert!(status.is_client_error());
    }
}

#[tokio::test]
async fn only_the_current_cloud_key_can_follow_and_it_cannot_take_over() {
    let s = setup().await;
    let old = hub_token(&s.world, &s.hub).await;
    let probe = request("probe");
    let wrong_key = json!({"hub_id":s.hub.hub_id,"public_key":Hub::new(9,Value::Null).jwk()});
    assert!(
        !send(&s.world.app, "POST", ENABLE, &bearer(DEVICE), &wrong_key)
            .await
            .0
            .is_success()
    );
    let token = s.enable().await;
    assert_eq!(s.follow(&old, &probe).await.0, StatusCode::FORBIDDEN);
    assert!(!send(&s.world.app, "POST", FOLLOW, &bearer(DEVICE), &probe)
        .await
        .0
        .is_success());
    for action in [
        "prepare",
        "stage",
        "drain",
        "release-if-drained",
        "refresh",
        "act",
    ] {
        assert_eq!(
            s.follow(&token, &request(action)).await.0,
            StatusCode::FORBIDDEN,
            "{action}"
        );
    }
    assert!(s.boxd.calls().is_empty());
    for action in ["probe", "page", "entries", "log"] {
        let (status, answer) = s.follow(&token, &request(action)).await;
        assert_eq!(status, StatusCode::OK, "{action}: {answer}");
        assert_eq!(answer["identity_id"], USER);
        assert!(answer.get("node_token").is_none());
    }
    let mut wrong = request("page");
    wrong["epoch"] = json!(25);
    assert_eq!(s.follow(&token, &wrong).await.0, StatusCode::FORBIDDEN);
    assert!(s.boxd.state().runner_secrets.is_empty());
    assert_eq!(s.boxd.state().machines.len(), 2);
}

#[tokio::test]
async fn grant_and_machine_are_rechecked_on_every_call_including_cached_tokens() {
    let s = setup().await;
    let token = s.enable().await;
    let probe = request("probe");
    assert_eq!(s.follow(&token, &probe).await.0, StatusCode::OK);
    let mut making = s.makings.get(s.tenant).await.unwrap().unwrap();
    making.asleep = true;
    s.makings.put(s.tenant, &making).await.unwrap();
    let calls = s.boxd.calls();
    assert!(!s.follow(&token, &probe).await.0.is_success());
    making.asleep = false;
    s.makings.put(s.tenant, &making).await.unwrap();
    let id = making.hub_id.unwrap();
    let mut grant = s.world.grants.get(s.tenant, id).await.unwrap().unwrap();
    grant.scopes.retain(|scope| scope != scopes::RUNNER_FOLLOW);
    s.world.grants.put(s.tenant, &grant).await.unwrap();
    assert!(!s.follow(&token, &probe).await.0.is_success());
    assert_eq!(s.boxd.calls(), calls);
}

impl Setup {
    async fn enable_with_coordinator(&self) -> String {
        let id = serde_json::from_value(self.hub.hub_id.clone()).unwrap();
        let mut previous = self
            .world
            .grants
            .get(self.tenant, id)
            .await
            .unwrap()
            .unwrap();
        // Only an operator-enabled hub receives this scope at activation.
        previous.scopes.push(scopes::COORDINATOR.into());
        self.world.grants.put(self.tenant, &previous).await.unwrap();
        self.enable().await
    }

    async fn coordinator(&self, token: &str) -> Value {
        self.signed(
            token,
            "/v1/hub/cloud/coordinator",
            &json!({"agent_id":"a".repeat(64)}),
        )
        .await
    }

    async fn signed(&self, token: &str, path: &str, body: &Value) -> Value {
        let (status, view) = self.post(token, path, body).await;
        assert_eq!(status, StatusCode::OK, "{path}: {view}");
        view
    }

    async fn post(&self, token: &str, path: &str, body: &Value) -> (StatusCode, Value) {
        let mut headers = dpop(&self.hub, token, "POST", path);
        headers.push(("x-aura-cloud-hub", "1".into()));
        send(&self.world.app, "POST", path, &headers, body).await
    }
}

#[tokio::test]
async fn one_hub_can_coordinate_agents_and_follow_without_another_device_request() {
    let s = setup().await;
    let token = s.enable_with_coordinator().await;
    let placed = s.coordinator(&token).await;
    assert_eq!(s.coordinator(&token).await, placed);
    let list = json!({"action":"list","name":""});
    let (status, inventory) = s.post(&token, "/v1/cloud/vms", &list).await;
    assert_eq!(status, StatusCode::OK, "{inventory}");
    assert_eq!(inventory["machines"], json!([]));
    s.makings.grant_slots(s.tenant, vec![1]);
    let start = json!({"protocol":1, "agent":"b".repeat(64),"install":"0123456789ab",
        "idempotency_key":"key-1", "node_token_hash":"f".repeat(64)});
    let (_, failure) = s.post(&token, "/v1/cloud/launches", &start).await;
    // Authorized as far as preflight. A missing CI image must still stop creation.
    assert_eq!(failure["error"]["code"], "SERVICE_NOT_READY", "{failure}");
    assert_eq!(s.follow(&token, &request("probe")).await.0, StatusCode::OK);
    assert_eq!(s.boxd.state().machines.len(), 3);
}

#[tokio::test]
async fn granting_cannot_introduce_coordinator_scope_or_undo_revocation() {
    let s = setup().await;
    let old = hub_token(&s.world, &s.hub).await;
    let (status, refusal) = s.post(&old, "/v1/cloud/launches", &json!({})).await;
    assert_eq!(status, StatusCode::UNAUTHORIZED, "{refusal}");
    assert!(refusal.to_string().contains("Select Cloud again"));
    let token = s.enable().await;
    let grant_id = serde_json::from_value(s.hub.hub_id.clone()).unwrap();
    let checked = s
        .world
        .grants
        .get(s.tenant, grant_id)
        .await
        .unwrap()
        .unwrap();
    assert!(!checked.scopes.iter().any(|s| s == scopes::COORDINATOR));
    let mut revoked = checked.clone();
    revoked.revoked_at_ms = Some(1);
    s.world.grants.put(s.tenant, &revoked).await.unwrap();
    assert!(!s
        .world
        .grants
        .replace(s.tenant, &checked, &checked)
        .await
        .unwrap());
    assert!(!s.follow(&token, &request("probe")).await.0.is_success());
    assert!(s.boxd.calls().is_empty());
}
