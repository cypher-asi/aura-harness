//! Start with a lost reservation response. Only preflight uses the launch
//! fake. The signed retries and all VM operations run through aura-api.
use super::{hub_token, request, setup, Setup, StatusCode, USER};
use aura_api::cloud_hubs::boxd::Capture;
use aura_launch::fake::{release, FakeBackend, BUILD};
use aura_launch::phases::{self, Access, Caller, Env, Prerequisites, SCHEMA_NEEDED};
use aura_launch::wire::{NodeToken, StartRequest, LAUNCH_PROTOCOL};
use serde_json::{json, Value};

const LAUNCHES: &str = "/v1/cloud/launches";

impl Setup {
    fn published_image(&self) -> Prerequisites {
        let image = release();
        let capture = Capture {
            id: image.snapshot.id.clone(),
            name: image.snapshot.name.clone(),
            version: image.snapshot.version,
        };
        self.boxd
            .state()
            .captures
            .insert(capture.id.clone(), capture);
        self.boxd.state().claim_reply = Some(
            json!({
                "node_id":"{machine}","build":BUILD,"port":8080,"protocol":2,"sealed":0,
                "tools":["git_ship"]
            })
            .to_string(),
        );
        self.makings.grant_slots(self.tenant, vec![1]);
        Prerequisites {
            schema: SCHEMA_NEEDED,
            release: Some(image),
        }
    }

    async fn reserved(&self, token: &NodeToken) -> (String, Value) {
        let fake = FakeBackend::default();
        let store = self.launches.for_tenant(self.tenant);
        let env = Env {
            provider: &fake.provider,
            store: store.as_ref(),
            clock: &fake.clock,
            entropy: &fake.entropy,
        };
        let tag = blake3::hash(format!("aura-owner:zid:{USER}").as_bytes()).to_hex();
        let caller = Caller {
            access: Access::Granted,
            fresh: true,
            user: self.tenant.user_id.to_string(),
            owner: tag[..8].into(),
            machine_base: format!("aura-vm-{}", &tag[..32]),
        };
        let prerequisites = self.published_image();
        let start = StartRequest {
            protocol: LAUNCH_PROTOCOL,
            install: "0123456789ab".into(),
            agent: "b".repeat(64),
            idempotency_key: "one-agent".into(),
            node_token_hash: token.hash(),
            plan: None,
        };
        let reserved = phases::start(env, &caller, &prerequisites, &start)
            .await
            .unwrap();
        (reserved.id.to_string(), json!(start))
    }

    async fn resume(&self, token: &str) -> Value {
        let node = NodeToken::from_bytes([17; 32]);
        let (id, retry) = self.reserved(&node).await;
        let start = self.signed(token, LAUNCHES, &retry).await;
        assert_eq!(start["id"], id);
        let advance = json!({"protocol":1,"node_token":node.reveal()});
        let path = format!("{LAUNCHES}/{id}/advance");
        // Lose an advance response after provider work, then reissue it.
        self.signed(token, &path, &advance).await;
        for _ in 0..20 {
            let result = self.signed(token, &path, &advance).await;
            assert_eq!(result["id"], id);
            if result["state"] == "ready_server" {
                let ready = json!({"protocol":1,"commit":"c".repeat(40)});
                let view = self
                    .signed(token, &format!("{LAUNCHES}/{id}/ready"), &ready)
                    .await;
                assert_eq!(view["state"], "ready", "{view}");
                return view;
            }
            assert!(
                matches!(result["state"].as_str(), Some("running" | "pending")),
                "{result}"
            );
        }
        panic!("launch did not become ready");
    }
}

fn reclaim(view: &Value) -> Value {
    json!({"protocol":1, "agent":"b".repeat(64),
        "expected_generation":view["machine"]["labels"]["aura.generation"],
        "node_token":NodeToken::from_bytes([18;32]).reveal()})
}

#[tokio::test]
async fn a_hub_resumes_a_lost_reservation_renews_the_claim_and_follows_the_same_runner() {
    let s = setup().await;
    let token = s.enable_with_coordinator().await;
    let placed = s.coordinator(&token).await;
    let before = s.follow(&token, &request("probe")).await;
    assert_eq!(before.0, StatusCode::OK);
    let view = s.resume(&token).await;
    let again = hub_token(&s.world, &s.hub).await;
    assert_eq!(s.coordinator(&again).await, placed);
    let claimed = s
        .signed(&again, &format!("{LAUNCHES}/claim"), &reclaim(&view))
        .await;
    assert_eq!(claimed["id"], view["id"]);
    assert_eq!(claimed["machine"]["node"]["tools"], json!(["git_ship"]));
    let list = s
        .signed(&again, "/v1/cloud/vms", &json!({"action":"list","name":""}))
        .await;
    assert_eq!(list["machines"].as_array().unwrap().len(), 1);
    assert_eq!(list["machines"][0]["name"], view["machine"]["name"]);
    assert_eq!(s.follow(&again, &request("page")).await, before);
    assert_eq!(
        s.boxd
            .calls()
            .iter()
            .filter(|c| c.starts_with("BuildMachine "))
            .count(),
        1
    );
    assert_eq!(
        s.boxd
            .state()
            .stdins
            .iter()
            .filter(|(c, _)| c.ends_with("node claim --stdin"))
            .count(),
        2
    );
}

#[tokio::test]
async fn a_machine_that_loses_isolation_never_receives_a_new_claim() {
    let s = setup().await;
    let token = s.enable().await;
    let view = s.resume(&token).await;
    let name = view["machine"]["name"].as_str().unwrap();
    let count = s.boxd.state().stdins.len();
    for (isolated, shared) in [(false, false), (true, true)] {
        {
            let mut state = s.boxd.state();
            let vm = state.machines.get_mut(name).unwrap();
            vm.isolated = isolated;
            vm.shared = shared;
        }
        let (status, _) = s
            .post(&token, &format!("{LAUNCHES}/claim"), &reclaim(&view))
            .await;
        assert!(!status.is_success(), "isolated={isolated}, shared={shared}");
        assert_eq!(s.boxd.state().stdins.len(), count);
    }
}

#[tokio::test]
async fn revoking_vm_spend_between_reservation_and_create_prevents_allocation() {
    let s = setup().await;
    let token = s.enable().await;
    let node = NodeToken::from_bytes([19; 32]);
    let (id, _) = s.reserved(&node).await;
    let path = format!("{LAUNCHES}/{id}/advance");
    let body = json!({"protocol":1,"node_token":node.reveal()});
    s.makings.grant_slots(s.tenant, vec![]);
    let (status, denied) = s.post(&token, &path, &body).await;
    assert!(!status.is_success(), "{denied}");
    assert!(
        matches!(
            denied["error"]["code"].as_str(),
            Some("ACCESS_DENIED" | "ACCESS_UNAVAILABLE")
        ),
        "{denied}"
    );
    assert!(!s
        .boxd
        .calls()
        .iter()
        .any(|c| c.starts_with("BuildMachine ")));
    s.makings.grant_slots(s.tenant, vec![1]);
    assert_eq!(s.signed(&token, &path, &body).await["id"], id);
    assert_eq!(
        s.boxd
            .calls()
            .iter()
            .filter(|c| c.starts_with("BuildMachine "))
            .count(),
        1
    );
}

#[tokio::test]
async fn revoking_vm_spend_blocks_wake_but_permits_sleep_and_cleanup() {
    let s = setup().await;
    let token = s.enable().await;
    let view = s.resume(&token).await;
    let path = format!("{LAUNCHES}/{}", view["id"].as_str().unwrap());
    let body = json!({"protocol":1});
    s.makings.grant_slots(s.tenant, vec![]);
    let asleep = s.signed(&token, &format!("{path}/sleep"), &body).await;
    assert_eq!(asleep["state"], "sleeping");
    let calls = s.boxd.calls();
    let (status, denied) = s.post(&token, &format!("{path}/wake"), &body).await;
    assert!(!status.is_success(), "{denied}");
    assert!(
        matches!(
            denied["error"]["code"].as_str(),
            Some("ACCESS_DENIED" | "ACCESS_UNAVAILABLE")
        ),
        "{denied}"
    );
    // Delegation still reads live hub inventory before denying spend.
    assert!(s.boxd.calls()[calls.len()..]
        .iter()
        .all(|c| c.starts_with("ListVms")));
    let mut headers = super::dpop(&s.hub, &token, "DELETE", &path);
    headers.push(("x-aura-cloud-hub", "1".into()));
    let (status, deleted) = super::send(&s.world.app, "DELETE", &path, &headers, &json!({})).await;
    assert_eq!(status, StatusCode::OK, "{deleted}");
    assert_eq!(deleted["state"], "failed");
}
