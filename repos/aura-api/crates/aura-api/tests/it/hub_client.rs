//! The hub's own client (`aura-hub-client`) against aura-api over HTTP:
//! a device registers the hub and grants its key, the hub beats with its
//! hub token, and a revoked grant stops it.

use crate::support::{app_with_hubs, token_for, FakeAccounts, HubParts, StubZauth, USER};
use aura_hub_client::{DeviceApi, HubApi, HubIdentity, HubKey};
use base64::engine::general_purpose::URL_SAFE_NO_PAD;
use base64::Engine;
use ed25519_dalek::{Signature, VerifyingKey};
use serde_json::json;
use std::sync::Arc;
use std::time::Duration;

/// aura-api on `127.0.0.1:0`, naming its own address as its origin.
pub(crate) async fn serve() -> String {
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let origin = format!("http://{}", listener.local_addr().unwrap());
    let zauth = StubZauth::start().await;
    let parts = HubParts {
        grants: Arc::default(),
        signs: true,
        origin: Some(origin.clone()),
        cloud: None,
        github: None,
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

#[tokio::test]
async fn a_hub_gets_a_gateway_token_for_its_agent_signed_with_the_published_key() {
    let origin = serve().await;
    let device = DeviceApi::new(&origin, Duration::from_secs(5)).unwrap();
    let zid = token_for(USER, "s1", 0);
    let registration = json!({
        "kind": "cloud", "state": "activating", "machine": "aura-hub-1",
        "domain": "aura-hub-1.boxd.sh",
    });
    let hub = device.register(&zid, &registration).await.unwrap();
    let key = HubKey::from_seed(&[11; 32]);
    device.grant(&zid, &hub.hub_id, &key.jwk()).await.unwrap();
    let identity = HubIdentity {
        origin: origin.clone(),
        hub_id: hub.hub_id.clone(),
        user: USER.to_string(),
    };
    let api = HubApi::new(identity, key, Duration::from_secs(5)).unwrap();
    let token = api.gateway_token("0a1b2c").await.unwrap();

    let (signed, signature) = token.rsplit_once('.').unwrap();
    let claims: serde_json::Value = serde_json::from_slice(
        &URL_SAFE_NO_PAD
            .decode(signed.split_once('.').unwrap().1)
            .unwrap(),
    )
    .unwrap();
    assert_eq!(claims["aud"], "aura-gateway");
    assert_eq!(claims["sub"], USER);
    assert_eq!(claims["agent"], "0a1b2c");
    assert_eq!(claims["iss"], origin);
    let lasts = claims["exp"].as_u64().unwrap() - claims["iat"].as_u64().unwrap();
    assert_eq!(lasts, 15 * 60);

    let keys: serde_json::Value = reqwest::get(format!("{origin}/.well-known/jwks.json"))
        .await
        .unwrap()
        .json()
        .await
        .unwrap();
    let x = URL_SAFE_NO_PAD
        .decode(keys["keys"][0]["x"].as_str().unwrap())
        .unwrap();
    let public = VerifyingKey::from_bytes(&x.try_into().unwrap()).unwrap();
    let signature = Signature::from_slice(&URL_SAFE_NO_PAD.decode(signature).unwrap()).unwrap();
    public.verify_strict(signed.as_bytes(), &signature).unwrap();

    assert!(
        api.gateway_token("a b").await.is_err(),
        "a plain agent id only"
    );
}

/// aura-api serving, a cloud hub of [`USER`] registered and granted, and
/// the hub's client.
pub(crate) async fn granted_hub() -> HubApi {
    let origin = serve().await;
    let device = DeviceApi::new(&origin, Duration::from_secs(5)).unwrap();
    let zid = token_for(USER, "s1", 0);
    let registration = json!({
        "kind": "cloud", "state": "active", "machine": "aura-hub-1",
        "domain": "aura-hub-1.boxd.sh",
    });
    let hub = device.register(&zid, &registration).await.unwrap();
    let key = HubKey::from_seed(&[11; 32]);
    device.grant(&zid, &hub.hub_id, &key.jwk()).await.unwrap();
    let identity = HubIdentity {
        origin,
        hub_id: hub.hub_id,
        user: USER.to_string(),
    };
    HubApi::new(identity, key, Duration::from_secs(5)).unwrap()
}
