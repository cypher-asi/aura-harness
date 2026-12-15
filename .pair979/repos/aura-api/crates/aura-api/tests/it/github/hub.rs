//! A hub reaches the GitHub routes with its hub token only while its
//! grant carries `hub:github`.

use super::service;
use crate::support::{app_with_hubs, token_for, FakeAccounts, HubParts, StubZauth, USER};
use aura_api::github::fake::FakeGithub;
use aura_api::hub_auth::{HubGrants, MemoryHubGrants};
use aura_hub_client::github::{codes, TokenAccess, TokenAsk};
use aura_hub_client::{DeviceApi, HubApi, HubIdentity, HubKey};
use serde_json::json;
use std::sync::Arc;
use std::time::Duration;

/// aura-api on `127.0.0.1:0` with a GitHub App, a cloud hub of [`USER`]
/// registered and granted; the origin, the hub's id and what the test
/// changes.
async fn served() -> (
    String,
    String,
    Arc<MemoryHubGrants>,
    Arc<FakeAccounts>,
    StubZauth,
) {
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let origin = format!("http://{}", listener.local_addr().unwrap());
    let zauth = StubZauth::start().await;
    let accounts = Arc::new(FakeAccounts::default());
    let parts = HubParts {
        grants: Arc::default(),
        signs: true,
        origin: Some(origin.clone()),
        cloud: None,
        github: Some(service(&FakeGithub::default())),
    };
    let app = app_with_hubs(
        zauth.identity(),
        Arc::clone(&accounts),
        None,
        aura_api::uploads::FILE_LIMIT,
        &parts,
    );
    tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });
    let device = DeviceApi::new(&origin, Duration::from_secs(5)).unwrap();
    let zid = token_for(USER, "s1", 0);
    let registration = json!({
        "kind": "cloud", "state": "active", "machine": "aura-hub-1",
        "domain": "aura-hub-1.boxd.sh",
    });
    let hub = device.register(&zid, &registration).await.unwrap();
    device
        .grant(&zid, &hub.hub_id, &HubKey::from_seed(&[11; 32]).jwk())
        .await
        .unwrap();
    (origin, hub.hub_id, parts.grants, accounts, zauth)
}

fn hub_api(origin: &str, hub_id: &str) -> HubApi {
    let identity = HubIdentity {
        origin: origin.to_string(),
        hub_id: hub_id.to_string(),
        user: USER.to_string(),
    };
    HubApi::new(
        identity,
        HubKey::from_seed(&[11; 32]),
        Duration::from_secs(5),
    )
    .unwrap()
}

#[tokio::test]
async fn a_hub_needs_the_github_scope() {
    let (origin, hub_id, grants, accounts, _zauth) = served().await;
    let api = hub_api(&origin, &hub_id);
    let connections = api.github_connections().await.unwrap();
    assert_eq!(connections.account, None);
    assert_eq!(connections.app.slug, "aura-test");
    let ask = TokenAsk {
        repo: "acme/app".into(),
        repository_id: None,
        access: TokenAccess::Land,
    };
    let refused = api.github_token(&ask).await.unwrap_err();
    assert!(
        refused.to_string().contains(codes::NOT_CONNECTED),
        "{refused}"
    );

    let tenant = *accounts.tenants.lock().unwrap().get(USER).unwrap();
    let hub = aura_db::Uuid::parse_str(&hub_id).unwrap();
    let mut grant = grants.get(tenant, hub).await.unwrap().unwrap();
    grant.scopes.retain(|scope| scope != "hub:github");
    grants.put(tenant, &grant).await.unwrap();
    let older = hub_api(&origin, &hub_id);
    for refused in [
        older.github_connections().await.unwrap_err(),
        older.github_token(&ask).await.unwrap_err(),
    ] {
        assert!(
            refused.to_string().contains("INSUFFICIENT_SCOPE"),
            "{refused}"
        );
    }
}

/// A hub granted before `hub:github` existed gets it when its user
/// renews the grant from a device (`extend`), and the hub's very next
/// call has it: its client exchanges its token again on the refusal.
#[tokio::test]
async fn a_renewed_older_grant_reaches_github_at_once() {
    let (origin, hub_id, grants, accounts, _zauth) = served().await;
    let tenant = *accounts.tenants.lock().unwrap().get(USER).unwrap();
    let hub = aura_db::Uuid::parse_str(&hub_id).unwrap();
    let mut grant = grants.get(tenant, hub).await.unwrap().unwrap();
    grant.scopes.retain(|scope| scope != "hub:github");
    grants.put(tenant, &grant).await.unwrap();
    let older = hub_api(&origin, &hub_id);
    let refused = older.github_connections().await.unwrap_err();
    assert!(
        refused.to_string().contains("INSUFFICIENT_SCOPE"),
        "{refused}"
    );

    let device = DeviceApi::new(&origin, Duration::from_secs(5)).unwrap();
    let renewed = device
        .extend(&token_for(USER, "s1", 0), &hub_id)
        .await
        .unwrap();
    assert!(renewed.scopes.iter().any(|scope| scope == "hub:github"));
    let connections = older.github_connections().await.unwrap();
    assert_eq!(connections.app.slug, "aura-test");
}
