use super::*;

use crate::fleet::CLAIM_COMMAND;
use crate::plans::tests::FakeCredentials;
use aura_core_auth::ProviderKind;
use aura_core_protocol::cloud::{NodeClaim, NODE_PROTOCOL};
use parking_lot::Mutex;

/// Answer the node's claims, keeping each in order.
fn keep_claims(fake: &FakeProvider) -> Arc<Mutex<Vec<NodeClaim>>> {
    let claims = Arc::new(Mutex::new(Vec::new()));
    let kept = Arc::clone(&claims);
    fake.on_exec(Arc::new(move |_, command, stdin| {
        if command != CLAIM_COMMAND {
            return crate::ExecOutput::default();
        }
        let claim: NodeClaim = serde_json::from_slice(stdin.unwrap_or_default()).expect("claim");
        let answer = serde_json::json!({
            "node_id": claim.node_id,
            "port": 8080,
            "sealed": 0,
            "protocol": NODE_PROTOCOL,
        });
        kept.lock().push(claim);
        crate::ExecOutput {
            exit_code: 0,
            stdout: serde_json::to_vec(&answer).expect("json"),
            stderr: Vec::new(),
        }
    }));
    claims
}

/// The Claude accounts `claim` routes between.
fn claude_accounts(claim: &NodeClaim) -> Vec<String> {
    (claim.plans.iter())
        .filter(|plan| plan.provider == "claude")
        .filter_map(|plan| plan.account.clone())
        .collect()
}

#[tokio::test]
async fn an_account_linked_after_a_node_was_claimed_reaches_it_before_its_next_turn() {
    let (hub, fake, dir) = hub();
    let claims = keep_claims(&fake);
    let credentials = Arc::new(FakeCredentials::default());
    let one = [("full", "tok-full")];
    credentials.link_several(&Owner::Local, ProviderKind::Claude, &one);
    hub.set_plan_credentials(credentials.clone());
    let agent = AgentId::generate();
    let project = dir.path().join("project");
    std::fs::create_dir_all(&project).expect("mkdir");
    adopt_machine(&hub, &fake, agent, &project, None).await;
    let hex = agent.to_hex();
    let boot = BootReporter::none();
    let node = || hub.current_node(&hex, &boot);

    node().await.expect("a node for the first turn");
    assert_eq!(claude_accounts(&claims.lock()[0]), ["full"]);

    let two = [("full", "tok-full"), ("room", "tok-room")];
    credentials.link_several(&Owner::Local, ProviderKind::Claude, &two);
    node().await.expect("a node for the next turn");
    let second = {
        let claims = claims.lock();
        assert_eq!(claims.len(), 2, "the node was sent its routes again");
        assert_eq!(claude_accounts(&claims[1]), ["full", "room"]);
        assert_eq!(claims[1].node_token, claims[0].node_token);
        let room = claims[1]
            .plans
            .iter()
            .find(|plan| plan.account.as_deref() == Some("room"));
        room.expect("the new account's route").env.clone()
    };
    assert_eq!(
        fake.secret_value(&second).as_deref(),
        Some("tok-room"),
        "its secret holds the account before the node routes to it"
    );
    assert!(
        fake.machine_secrets("aura-sc01-0101").contains(&second),
        "a machine made before the account's secret existed lists it now"
    );

    node().await.expect("a node for the turn after");
    assert_eq!(claims.lock().len(), 2, "nothing changed: nothing sent");
}

#[tokio::test]
async fn a_resync_sets_every_secret_again_and_renews_each_idle_nodes_routes_at_once() {
    let (hub, fake, dir) = hub();
    let claims = keep_claims(&fake);
    let credentials = Arc::new(FakeCredentials::default());
    credentials.link_several(&Owner::Local, ProviderKind::Claude, &[("full", "tok-full")]);
    hub.set_plan_credentials(credentials.clone());
    let agent = AgentId::generate();
    let project = dir.path().join("project");
    std::fs::create_dir_all(&project).expect("mkdir");
    adopt_machine(&hub, &fake, agent, &project, None).await;
    hub.current_node(&agent.to_hex(), &BootReporter::none())
        .await
        .expect("a node for the first turn");
    let sets = fake.calls_matching("SetSecret(").len();

    let resync = hub.resync_plans(&Owner::Local).await.expect("resync");

    assert_eq!(resync.machines, 1);
    assert_eq!(resync.sent_now, 1, "the idle node got its routes now");
    assert!(
        fake.calls_matching("SetSecret(").len() > sets,
        "unchanged tokens are set again"
    );
    let claims = claims.lock();
    assert_eq!(claims.len(), 2);
    assert_eq!(claims[1].node_token, claims[0].node_token);
}
