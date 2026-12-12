use super::*;

use aura_core_auth::ProviderKind;
use aura_core_protocol::cloud::PlanTemplate;

/// `owner`'s Claude route in `slot`, for account `id`.
fn claude(owner: &str, slot: usize, id: &str) -> PlanTemplate {
    PlanTemplate {
        provider: "claude".into(),
        env: crate::names::plan_slot_secret(owner, "inst-1", ProviderKind::Claude, slot)
            .expect("name"),
        headers: Vec::new(),
        system_preamble: None,
        placeholder: None,
        account: Some(id.into()),
        label: Some(format!("{id}@x.com")),
    }
}

/// A fleet whose nodes answer their claims, kept in order.
fn fleet_keeping_claims() -> (Arc<VmFleet>, FakeProvider, Arc<Mutex<Vec<NodeClaim>>>) {
    let (fleet, fake, _) = fleet(Duration::from_secs(300));
    let claims = Arc::new(Mutex::new(Vec::<NodeClaim>::new()));
    let kept = Arc::clone(&claims);
    fake.on_exec(Arc::new(move |_, _, stdin| {
        let claim: NodeClaim =
            serde_json::from_slice(stdin.unwrap_or_default()).expect("claim json");
        let answer = claimed(&claim, NODE_PROTOCOL);
        kept.lock().push(claim);
        answer
    }));
    (fleet, fake, claims)
}

/// Alice's machine for `aa`, routing Claude calls by her one account.
async fn provision_with_one_account(fleet: &VmFleet, fake: &FakeProvider) {
    let route = claude(ALICE, 0, "full");
    fake.set_secret(&crate::provider::HostSecret {
        name: route.env.clone(),
        value: zeroize::Zeroizing::new("tok-full".into()),
        domains: vec!["api.anthropic.com".into()],
        replace_in: Vec::new(),
    })
    .await
    .expect("secret");
    let mut aa = request("aa", MachineOrigin::Fresh);
    aa.secrets = vec![route.env.clone()];
    aa.plans = vec![route];
    fleet.provision(aa).await.expect("provision");
}

#[tokio::test]
async fn new_routes_reach_a_claimed_node_on_its_tokens_with_their_secrets_attached() {
    let (fleet, fake, claims) = fleet_keeping_claims();
    provision_with_one_account(&fleet, &fake).await;

    let routes = vec![claude(ALICE, 0, "full"), claude(ALICE, 1, "room")];
    fleet.set_plans("aa", routes.clone());
    fleet.ensure_awake("aa").await.expect("awake");

    let claims = claims.lock();
    assert_eq!(claims.len(), 2, "the node got its new routes");
    assert_eq!(claims[1].plans, routes);
    assert_eq!(
        claims[1].node_token, claims[0].node_token,
        "on the tokens it holds, so work running there goes on"
    );
    assert_eq!(
        fleet
            .node_token("aa")
            .map(|token| token.expose().to_string()),
        Some(claims[0].node_token.clone())
    );
    assert_eq!(
        fake.machine_secrets("aura-re36-aa"),
        [routes[0].env.clone(), routes[1].env.clone()],
        "the machine lists the second account's secret now"
    );
}

#[tokio::test]
async fn routes_that_did_not_change_are_not_sent_again() {
    let (fleet, fake, claims) = fleet_keeping_claims();
    provision_with_one_account(&fleet, &fake).await;

    fleet.set_plans("aa", vec![claude(ALICE, 0, "full")]);
    fleet.ensure_awake("aa").await.expect("awake");

    assert_eq!(claims.lock().len(), 1, "its claim sent them already");
    assert_eq!(
        fake.calls_matching("AttachSecrets").len(),
        1,
        "boxd is asked once, at the claim"
    );
}

#[tokio::test]
async fn a_refresh_sends_the_routes_again_with_the_machines_secrets_read_again() {
    let (fleet, fake, claims) = fleet_keeping_claims();
    provision_with_one_account(&fleet, &fake).await;

    fleet.refresh_plans("aa");
    fleet.ensure_awake("aa").await.expect("awake");

    let claims = claims.lock();
    assert_eq!(claims.len(), 2, "the same routes, sent again");
    assert_eq!(claims[1].plans, claims[0].plans);
    assert_eq!(claims[1].node_token, claims[0].node_token);
    assert_eq!(fake.calls_matching("AttachSecrets").len(), 2);
}

#[tokio::test]
async fn an_idle_awake_node_is_sent_refreshed_routes_at_once_and_only_once() {
    let (fleet, fake, claims) = fleet_keeping_claims();
    provision_with_one_account(&fleet, &fake).await;
    assert!(
        !fleet.resend_plans_if_awake("aa").await.expect("resend"),
        "its claim sent them already"
    );

    fleet.refresh_plans("aa");
    assert!(fleet.resend_plans_if_awake("aa").await.expect("resend"));
    assert_eq!(claims.lock().len(), 2, "sent again now");
    assert_eq!(fake.calls_matching("AttachSecrets").len(), 2);

    fleet.ensure_awake("aa").await.expect("awake");
    assert_eq!(claims.lock().len(), 2, "its next work sends nothing more");
}

#[tokio::test]
async fn a_busy_node_is_sent_refreshed_routes_at_once_too() {
    let (fleet, fake, claims) = fleet_keeping_claims();
    provision_with_one_account(&fleet, &fake).await;
    fleet.refresh_plans("aa");
    let work = fleet.begin_work("aa");
    assert!(fleet.resend_plans_if_awake("aa").await.expect("resend"));
    {
        let claims = claims.lock();
        assert_eq!(claims.len(), 2, "sent while its turn runs");
        assert_eq!(
            claims[1].node_token, claims[0].node_token,
            "on the tokens it holds: the turn goes on"
        );
    }
    drop(work);
    fleet.ensure_awake("aa").await.expect("awake");
    assert_eq!(claims.lock().len(), 2, "its next work sends nothing more");
}

#[tokio::test]
async fn a_machine_taken_back_after_a_restart_is_given_the_secrets_its_routes_name() {
    let (fleet, fake, claims) = fleet_keeping_claims();
    fake.insert_machine(MachineInfo {
        id: "vm-9".into(),
        name: "aura-re36-aa".into(),
        status: MachineStatus::Running,
        region: String::new(),
        vcpu: 4,
        memory_bytes: 0,
        disk_bytes: 0,
        domain: "aura-re36-aa.boxd.sh".into(),
        public_ip: String::new(),
        ssh_port: 0,
        isolated: true,
        shared: false,
        labels: [(LABEL_OWNER.to_string(), ALICE.to_string())].into(),
        source: None,
        created_ms: 0,
        boot_ms: 0,
        last_connected_ms: 0,
    });
    let routes = vec![claude(ALICE, 0, "full"), claude(ALICE, 1, "room")];
    (fleet.adopt(
        "aa",
        "0://terminal/aa",
        "p1",
        "aura-re36-aa",
        (ALICE, routes.clone()),
        None,
    ))
    .await
    .expect("adopt");

    fleet.ensure_awake("aa").await.expect("awake");

    assert_eq!(
        fake.machine_secrets("aura-re36-aa"),
        [routes[0].env.clone(), routes[1].env.clone()]
    );
    assert_eq!(claims.lock()[0].plans, routes);
}

#[tokio::test]
async fn a_machine_labelled_for_someone_else_is_claimed_as_its_placement() {
    let (fleet, fake, claims) = fleet_keeping_claims();
    fake.insert_machine(MachineInfo {
        id: "vm-9".into(),
        name: "aura-re36-aa".into(),
        status: MachineStatus::Running,
        region: String::new(),
        vcpu: 4,
        memory_bytes: 0,
        disk_bytes: 0,
        domain: "aura-re36-aa.boxd.sh".into(),
        public_ip: String::new(),
        ssh_port: 0,
        isolated: true,
        shared: false,
        labels: [(LABEL_OWNER.to_string(), BOB.to_string())].into(),
        source: None,
        created_ms: 0,
        boot_ms: 0,
        last_connected_ms: 0,
    });
    let routes = vec![claude(ALICE, 0, "full")];
    fleet
        .adopt(
            "aa",
            "0://terminal/aa",
            "p1",
            "aura-re36-aa",
            (ALICE, routes.clone()),
            None,
        )
        .await
        .expect("adopt");
    fleet.ensure_awake("aa").await.expect("awake");

    let claim = claims.lock()[0].clone();
    assert_eq!(claim.owner.as_deref(), Some(ALICE));
    assert_eq!(claim.plans, routes);
    assert!(
        crate::names::is_plan_secret_of(&claim.plans[0].env, claim.owner.as_deref().unwrap_or("")),
        "the node accepts a secret named for the claim's owner"
    );
    assert_eq!(
        fake.machine("aura-re36-aa")
            .and_then(|machine| machine.labels.get(LABEL_OWNER).cloned()),
        Some(ALICE.to_string())
    );
}

#[tokio::test]
async fn only_the_machine_owners_plan_secrets_are_attached() {
    let (fleet, fake, _claims) = fleet_keeping_claims();
    provision_with_one_account(&fleet, &fake).await;

    fleet.set_plans("aa", vec![claude(ALICE, 0, "full"), claude(BOB, 1, "bobs")]);
    fleet.ensure_awake("aa").await.expect("awake");

    assert_eq!(
        fake.machine_secrets("aura-re36-aa"),
        [claude(ALICE, 0, "full").env]
    );
}
