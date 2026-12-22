//! A made hub reserves its coordinator over HTTP with its own DPoP key.

mod launches;

use super::{FakeAccounts, MemoryMakings, World};
use crate::support::{token_for, OTHER_USER, USER};
use aura_api::cloud_hubs::fake::FakeBoxd;
use aura_api::hub_auth::MemoryHubGrants;
use aura_hub_client::{DeviceApi, HubApi, HubApiError, HubIdentity, HubKey};
use ring::rand::{SecureRandom, SystemRandom};
use serde_json::json;
use std::sync::atomic::Ordering;
use std::sync::Arc;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

const AGENT: &str = "abcdef0123456789abcdef0123456789abcdef0123456789abcdef0123456789";
const TIMEOUT: Duration = Duration::from_secs(5);

struct Made {
    world: World,
    identity: HubIdentity,
    api: HubApi,
}

async fn made(coordinator_slots: bool) -> Made {
    made_with(coordinator_slots, &Stores::default()).await
}

#[derive(Default)]
struct Stores {
    accounts: Arc<FakeAccounts>,
    grants: Arc<MemoryHubGrants>,
    makings: Arc<MemoryMakings>,
    agent_launch: bool,
}

async fn opt_in(world: &World, stores: &Stores, identity: &HubIdentity, key: &HubKey) {
    use aura_api::hub_auth::{scopes, HubGrants};
    let tenant = stores.accounts.tenants.lock().unwrap()[USER];
    let id = identity.hub_id.parse().unwrap();
    let grant = stores.grants.get(tenant, id).await.unwrap().unwrap();
    assert!(!grant.scopes.iter().any(|s| s == scopes::AGENT_LAUNCH));
    let body = serde_json::json!({"hub_id":id,"public_key":key.jwk(),"agent_launch":true});
    let (status, reply) = world.post_to(USER, &body, "/v1/hub/grants", 0).await;
    assert_eq!(status, reqwest::StatusCode::OK, "{reply}");
}

async fn made_with(coordinator_slots: bool, stores: &Stores) -> Made {
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let origin = format!("http://{}", listener.local_addr().unwrap());
    let world = World::with_stores(
        &origin,
        coordinator_slots,
        stores.accounts.clone(),
        stores.grants.clone(),
        |hubs| {
            hubs.makings = stores.makings.clone();
            hubs.launches = Arc::new(aura_api::launches::MakingsLaunches::new(
                stores.makings.clone(),
            ));
        },
    )
    .await;
    // Token validation checks the grant's expiry against wall time.
    let now = SystemTime::now().duration_since(UNIX_EPOCH).unwrap();
    world
        .now
        .store(now.as_millis().try_into().unwrap(), Ordering::SeqCst);
    let mut seed = [0; 32];
    SystemRandom::new().fill(&mut seed).unwrap();
    let key = HubKey::from_seed(&seed);
    world.boxd.state().public_key = Some(serde_json::to_string(&key.jwk()).unwrap());
    let hub = world.make(USER, 5).await;
    assert_eq!(hub["state"], "ready", "{hub}");
    let identity = HubIdentity {
        origin,
        hub_id: hub["hub_id"].as_str().unwrap().to_string(),
        user: USER.to_string(),
    };
    if stores.agent_launch {
        opt_in(&world, stores, &identity, &key).await;
    }
    let app = world.app.clone();
    tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });
    let api = HubApi::new(identity.clone(), key, TIMEOUT).unwrap();
    api.heartbeat(1, true).await.unwrap();
    Made {
        world,
        identity,
        api,
    }
}

fn assert_refused(error: &HubApiError, expected_status: u16, expected_code: &str) {
    assert!(
        matches!(error, HubApiError::Refused { status, code, .. }
        if *status == expected_status && code == expected_code),
        "{error}"
    );
}

#[tokio::test]
async fn retry_returns_the_same_private_machine_without_creating_another() {
    let Made {
        world,
        identity,
        api,
    } = made(true).await;
    let machine = api.reserve_coordinator(AGENT).await.unwrap();
    assert_eq!(api.reserve_coordinator(AGENT).await.unwrap(), machine);
    assert_eq!(world.created(), 2, "one hub and one coordinator");
    let hub = &world.machines()[0];
    let state = world.boxd.state();
    let vm = &state.machines[&machine];
    assert!(vm.isolated && !vm.shared);
    assert_eq!(vm.labels["aura.role"], "coordinator");
    assert_eq!(
        vm.labels["aura.user"],
        state.machines[hub].labels["aura.user"]
    );
    assert_eq!(vm.labels["aura.hub"], identity.hub_id);
    assert_eq!(vm.labels["aura.agent"], AGENT);
}

#[tokio::test]
async fn no_credentials_or_no_coordinator_scope_cannot_reserve() {
    let Made {
        world,
        identity,
        api,
    } = made(false).await;
    let before = world.boxd.calls();
    let response = reqwest::Client::new()
        .post(format!("{}/v1/hub/cloud/coordinator", identity.origin))
        .json(&json!({"agent_id": AGENT}))
        .send()
        .await
        .unwrap();
    assert_eq!(response.status(), reqwest::StatusCode::UNAUTHORIZED);
    let error = api.reserve_coordinator(AGENT).await.unwrap_err();
    assert_refused(&error, 403, "INSUFFICIENT_SCOPE");
    assert_eq!(world.boxd.calls(), before);
}

#[tokio::test]
async fn another_users_hub_in_the_org_blocks_reservation() {
    let Made { world, api, .. } = made(true).await;
    let mut other = FakeBoxd::holder("aura-hub-other");
    other.labels.insert("aura.role".into(), "hub".into());
    other.labels.insert("aura.user".into(), OTHER_USER.into());
    world.boxd.put_machine(other);
    let error = api.reserve_coordinator(AGENT).await.unwrap_err();
    assert_refused(&error, 409, "CLOUD_ORG_SHARED");
    assert_eq!(world.created(), 1);
}

#[tokio::test]
async fn retry_refuses_a_machine_bound_to_another_agent() {
    let Made { world, api, .. } = made(true).await;
    let machine = api.reserve_coordinator(AGENT).await.unwrap();
    let other = "b".repeat(64);
    let mut vm = world.boxd.state().machines[&machine].clone();
    vm.labels.insert("aura.agent".into(), other.clone());
    world.boxd.put_machine(vm);
    let error = api.reserve_coordinator(AGENT).await.unwrap_err();
    assert_refused(&error, 409, "COORDINATOR_REFUSED");
    assert_eq!(world.created(), 2);
    assert_eq!(
        world.boxd.state().machines[&machine].labels["aura.agent"],
        other
    );
}

#[tokio::test]
async fn revocation_blocks_retry_with_the_cached_token() {
    let Made {
        world,
        identity,
        api,
    } = made(true).await;
    api.reserve_coordinator(AGENT).await.unwrap();
    let before = world.boxd.calls();
    let device = DeviceApi::new(&identity.origin, TIMEOUT).unwrap();
    device
        .revoke(&token_for(USER, "session-1", 0), &identity.hub_id)
        .await
        .unwrap();
    let error = api.reserve_coordinator(AGENT).await.unwrap_err();
    assert!(error.is_not_live(), "{error}");
    assert_eq!(world.boxd.calls(), before);
}
