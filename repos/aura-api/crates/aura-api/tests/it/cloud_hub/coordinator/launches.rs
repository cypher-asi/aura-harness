//! Real grant exchange and DPoP against a loopback API, with fake boxd and Blob.
use super::{made_with, token_for, Made, Stores, AGENT, USER};
use aura_api::hub_auth::{scopes, HubGrants};
use aura_launch::wire::NodeToken;
use reqwest::{Method, StatusCode};
use serde_json::{json, Value};

fn start(node: &NodeToken) -> Value {
    json!({"protocol":1, "agent":AGENT, "install":"0123456789ab",
        "idempotency_key":"key-1", "node_token_hash":node.hash().to_hex()})
}

impl Made {
    async fn post(&self, path: &str, body: &Value) -> reqwest::Response {
        self.api
            .agent_request(Method::POST, &format!("/v1/cloud/{path}"))
            .await
            .unwrap()
            .json(body)
            .send()
            .await
            .unwrap()
    }

    async fn launch(&self, path: &str, body: &Value) -> Value {
        let response = self.post(path, body).await;
        let status = response.status();
        let view = response.json().await.unwrap();
        assert_eq!(status, StatusCode::OK, "{view}");
        view
    }
}

#[tokio::test]
async fn coordinator_scope_and_marked_device_tokens_cannot_launch() {
    let stores = Stores::default();
    let made = made_with(true, &stores).await;
    let tenant = stores.accounts.tenants.lock().unwrap()[USER];
    stores.makings.grant_slots(tenant, vec![1]);
    let url = format!("{}/v1/cloud/launches", made.identity.origin);
    let before = made.world.boxd.calls();
    let client = reqwest::Client::new();
    let body = start(&NodeToken::from_bytes([9; 32]));
    let signed = made.post("launches", &body).await;
    assert_eq!(signed.status(), StatusCode::UNAUTHORIZED);
    let hub = made.api.token().await.unwrap();
    let device = token_for(USER, "session-1", 0);
    for (marker, token) in [("1", &hub), ("1", &device), ("0", &device)] {
        let response = client
            .post(&url)
            .bearer_auth(token)
            .header("x-aura-cloud-hub", marker)
            .json(&body)
            .send()
            .await
            .unwrap();
        assert_eq!(response.status(), StatusCode::UNAUTHORIZED);
    }
    assert_eq!(made.world.boxd.calls(), before);
}

#[tokio::test]
async fn signed_requests_are_not_replayable_or_portable_to_another_tenant() {
    let stores = Stores {
        agent_launch: true,
        ..Stores::default()
    };
    let made = made_with(false, &stores).await;
    let list = json!({"action":"list","name":""});
    let signed = made
        .api
        .agent_request(Method::POST, "/v1/cloud/vms")
        .await
        .unwrap()
        .json(&list);
    let replay = signed.try_clone().unwrap();
    assert_eq!(signed.send().await.unwrap().status(), StatusCode::OK);
    assert_eq!(
        replay.send().await.unwrap().status(),
        StatusCode::UNAUTHORIZED
    );
    stores
        .accounts
        .tenants
        .lock()
        .unwrap()
        .get_mut(USER)
        .unwrap()
        .user_id = aura_db::Uuid::now_v7();
    assert!(!made.post("vms", &list).await.status().is_success());
    let start = start(&NodeToken::from_bytes([9; 32]));
    let response = made.post("launches", &start).await;
    assert_eq!(response.status(), StatusCode::UNAUTHORIZED);
    assert_eq!(made.world.created(), 1);
}

#[tokio::test]
async fn scoped_owner_launches_and_claims_only_while_live() {
    let stores = Stores {
        agent_launch: true,
        ..Stores::default()
    };
    let made = made_with(false, &stores).await;
    let tenant = stores.accounts.tenants.lock().unwrap()[USER];
    let node = NodeToken::from_bytes([9; 32]);
    let denied = made.post("launches", &start(&node)).await;
    assert!(denied.text().await.unwrap().contains("ACCESS_DENIED"));
    stores.makings.grant_slots(tenant, vec![1]);
    made.world.boxd.state().claim_reply = Some(
        json!({"node_id":"{machine}","build":crate::published::build_id(),
            "port":8080,"protocol":2,"sealed":0})
        .to_string(),
    );
    let started = made.launch("launches", &start(&node)).await;
    let id = started["id"].as_str().unwrap();
    let advance = json!({"protocol":1,"node_token":node.reveal()});
    for _ in 0..20 {
        let path = format!("launches/{id}/advance");
        let view = made.launch(&path, &advance).await;
        if view["state"] == "ready_server" {
            break;
        }
        assert!(
            matches!(view["state"].as_str(), Some("running" | "pending")),
            "{view}"
        );
    }
    let claim =
        json!({"protocol":1,"agent":AGENT,"node_token":NodeToken::from_bytes([5;32]).reveal()});
    let claimed = made.launch("launches/claim", &claim).await;
    assert_eq!(claimed["id"], id, "{claimed}");
    let list = json!({"action":"list","name":""});
    let inventory = made.launch("vms", &list).await;
    assert_eq!(inventory["machines"].as_array().unwrap().len(), 1);

    let hub_id = made.identity.hub_id.parse().unwrap();
    let mut grant = stores.grants.get(tenant, hub_id).await.unwrap().unwrap();
    grant.scopes.retain(|s| s != scopes::AGENT_LAUNCH);
    stores.grants.put(tenant, &grant).await.unwrap();
    let before = made.world.boxd.calls();
    let refused = made.post("launches/claim", &claim).await;
    assert_eq!(refused.status(), StatusCode::UNAUTHORIZED);
    assert!(!made.post("vms", &list).await.status().is_success());
    grant.scopes.push(scopes::AGENT_LAUNCH.into());
    grant.revoked_at_ms = Some(1);
    stores.grants.put(tenant, &grant).await.unwrap();
    let revoked = made.post("launches", &start(&node)).await;
    assert_eq!(revoked.status(), StatusCode::UNAUTHORIZED);
    assert_eq!(made.world.boxd.calls(), before);
}
