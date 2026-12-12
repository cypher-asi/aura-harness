//! The hub's own client (`aura-hub-client`) against aura-api over HTTP:
//! a device registers the hub and grants its key, the hub beats with its
//! hub token, and a revoked grant stops it.

use crate::support::{app_with_hubs, token_for, FakeAccounts, HubParts, StubZauth, USER};
use aura_hub_client::{DeviceApi, HubApi, HubIdentity, HubKey};
use serde_json::json;
use std::sync::Arc;
use std::time::Duration;

/// aura-api on `127.0.0.1:0`, naming its own address as its origin.
async fn serve() -> String {
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let origin = format!("http://{}", listener.local_addr().unwrap());
    let zauth = StubZauth::start().await;
    let parts = HubParts {
        grants: Arc::default(),
        signs: true,
        origin: Some(origin.clone()),
    };
    let app = app_with_hubs(
        zauth.identity(),
        Arc::new(FakeAccounts::default()),
        None,
        aura_api::uploads::FILE_LIMIT,
        &parts,
    );
    tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });
    origin
}

#[tokio::test]
async fn a_device_grants_the_hub_which_beats_until_revoked() {
    let origin = serve().await;
    let device = DeviceApi::new(&origin, Duration::from_secs(5)).unwrap();
    let zid = token_for(USER, "s1", 0);
    let registration = json!({
        "kind": "cloud", "state": "activating", "machine": "aura-hub-1",
        "domain": "aura-hub-1.boxd.sh", "wire_version": 1,
    });
    let hub = device.register(&zid, &registration).await.unwrap();
    let key = HubKey::from_seed(&[11; 32]);
    let grant = device.grant(&zid, &hub.hub_id, &key.jwk()).await.unwrap();
    assert_eq!(grant.jkt, key.thumbprint());
    assert_eq!(grant.user, USER);

    let identity = HubIdentity {
        origin: origin.clone(),
        hub_id: hub.hub_id.clone(),
        user: grant.user,
    };
    let api = HubApi::new(identity, key, Duration::from_secs(5)).unwrap();
    api.heartbeat(2, true).await.unwrap();
    api.heartbeat(2, false).await.unwrap();
    let found = device.hub(&zid).await.unwrap().unwrap();
    assert_eq!(found.state, "active");

    let later_device = token_for(USER, "s2", 3600);
    device.revoke(&later_device, &hub.hub_id).await.unwrap();
    let refused = api.heartbeat(2, false).await.unwrap_err();
    assert!(refused.is_not_live(), "{refused}");
}

#[tokio::test]
async fn a_hub_with_another_key_gets_no_token() {
    let origin = serve().await;
    let device = DeviceApi::new(&origin, Duration::from_secs(5)).unwrap();
    let zid = token_for(USER, "s1", 0);
    let registration = json!({
        "kind": "cloud", "state": "activating", "machine": "aura-hub-1",
        "domain": "aura-hub-1.boxd.sh",
    });
    let hub = device.register(&zid, &registration).await.unwrap();
    let granted = HubKey::from_seed(&[11; 32]);
    device
        .grant(&zid, &hub.hub_id, &granted.jwk())
        .await
        .unwrap();
    let identity = HubIdentity {
        origin,
        hub_id: hub.hub_id,
        user: USER.to_string(),
    };
    let thief = HubApi::new(
        identity,
        HubKey::from_seed(&[12; 32]),
        Duration::from_secs(5),
    )
    .unwrap();
    assert!(thief.token().await.is_err());
}
