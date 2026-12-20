//! `/v1/cloud/launches` in aura-api, over the HTTP router with a fake
//! boxd, GitHub and Blob: a launch runs to ready and the old `/vms` path
//! sees its machine; a sleeping machine the old path made (EXP294's case)
//! stays as it was beside a new launch; and the store keeps the contract.

use super::diagnostics::{authorize, linked_with};
use super::*;
use aura_api::cloud_hubs::Makings;
use aura_launch::wire::NodeToken;

const LAUNCHES: &str = "/v1/cloud/launches";

fn start_body(agent: char, key: &str, token: &NodeToken) -> Value {
    json!({
        "protocol": 1,
        "agent": agent.to_string().repeat(64),
        "install": INSTALL,
        "idempotency_key": key,
        "node_token_hash": token.hash().to_hex(),
    })
}

/// Advance `id` until the server phases end; its last view.
async fn run(world: &World, id: &str, token: &NodeToken) -> Value {
    let body = json!({"protocol": 1, "node_token": token.reveal()});
    for _ in 0..20 {
        let answer = world
            .post_json(&format!("{LAUNCHES}/{id}/advance"), &body)
            .await;
        assert_eq!(answer.status, StatusCode::OK, "{}", answer.text);
        let view = answer.json();
        if !matches!(
            view["state"].as_str(),
            Some("running" | "pending" | "cleanup_pending")
        ) {
            return view;
        }
    }
    panic!("launch {id} never settled");
}

fn old_list(machines: &Value) -> Vec<String> {
    machines["machines"]
        .as_array()
        .unwrap()
        .iter()
        .map(|vm| vm["name"].as_str().unwrap().to_owned())
        .collect()
}

#[tokio::test]
async fn a_launch_runs_to_ready_and_both_paths_see_its_machine() {
    let memory = Arc::new(MemoryMakings::default());
    let (_blob, world, boxd, req) = linked_with(Arc::clone(&memory)).await;
    authorize(&world);
    let capabilities = world
        .send("GET", &format!("{LAUNCHES}/capabilities"), false, None)
        .await;
    assert_eq!(
        capabilities.json(),
        json!({"launch_protocol": 1, "claim": true})
    );
    let token = NodeToken::from_bytes([9; 32]);
    let started = world
        .post_json(LAUNCHES, &start_body('a', "key-1", &token))
        .await;
    assert_eq!(started.status, StatusCode::OK, "{}", started.text);
    let id = started.json()["id"].as_str().unwrap().to_owned();
    let view = run(&world, &id, &token).await;
    assert_eq!(view["state"], "ready_server", "{view}");
    let name = view["machine"]["name"].as_str().unwrap().to_owned();
    assert_eq!(
        name,
        req["name"].as_str().unwrap(),
        "the account's primary name"
    );
    // The old path lists it, and refuses a second machine for its member.
    let listed = world
        .post_json(VMS, &json!({"action":"list","name":""}))
        .await;
    assert_eq!(old_list(&listed.json()), vec![name.clone()]);
    assert_eq!(world.post_json(VMS, &req).await.code(), "VM_SLOT_OCCUPIED");
    // The claim carried the client's token, not one the server made.
    let claim = boxd
        .state()
        .stdins
        .iter()
        .rev()
        .find(|(c, _)| c.ends_with("node claim --stdin"))
        .cloned();
    let claim: Value = serde_json::from_slice(&claim.unwrap().1).unwrap();
    assert_eq!(claim["node_token"], token.reveal());
    let gone = world
        .send("DELETE", &format!("{LAUNCHES}/{id}"), true, None)
        .await;
    assert_eq!(gone.json()["state"], "failed", "{}", gone.text);
    assert!(!boxd.state().machines.contains_key(&name));
    let listed = world
        .post_json(VMS, &json!({"action":"list","name":""}))
        .await;
    assert!(old_list(&listed.json()).is_empty());
}

/// Every `node claim` the fake boxd ran, as the node read it.
fn node_claims(boxd: &FakeBoxd) -> Vec<Value> {
    let stdins = boxd.state().stdins.clone();
    stdins
        .iter()
        .filter(|(command, _)| command.ends_with("node claim --stdin"))
        .map(|(_, stdin)| serde_json::from_slice(stdin).unwrap())
        .collect()
}

/// An app that restarted holds neither the launch's id nor its token: it
/// has the node claimed again by the member, with a token of its own.
/// Both claims last the day the app counts on, not the hour that cut
/// every launched machine off.
#[tokio::test]
async fn a_launched_node_is_claimed_again_for_its_member_and_for_a_day() {
    let memory = Arc::new(MemoryMakings::default());
    let (_blob, world, boxd, _req) = linked_with(Arc::clone(&memory)).await;
    authorize(&world);
    let token = NodeToken::from_bytes([9; 32]);
    let started = world
        .post_json(LAUNCHES, &start_body('a', "key-1", &token))
        .await;
    let id = started.json()["id"].as_str().unwrap().to_owned();
    run(&world, &id, &token).await;

    let fresh = NodeToken::from_bytes([5; 32]);
    let claim = |agent: char| {
        let agent = agent.to_string().repeat(64);
        json!({"protocol": 1, "agent": agent, "node_token": fresh.reveal()})
    };
    let path = format!("{LAUNCHES}/claim");
    let claimed = world.post_json(&path, &claim('a')).await;
    assert_eq!(claimed.status, StatusCode::OK, "{}", claimed.text);
    assert_eq!(claimed.json()["id"].as_str(), Some(id.as_str()));
    assert!(!claimed.text.contains(&fresh.reveal()), "never echoed");
    let claims = node_claims(&boxd);
    assert_eq!(claims.len(), 2);
    let (first, last) = (&claims[0], &claims[1]);
    assert_eq!(last["node_token"], fresh.reveal());
    assert_eq!(
        (&last["node_id"], &last["owner"]),
        (&first["node_id"], &first["owner"])
    );
    assert_eq!(first["expires_in_secs"], 86_400);
    assert_eq!(last["expires_in_secs"], 86_400);
    let refused = world.post_json(&path, &claim('c')).await;
    assert_eq!(refused.status, StatusCode::NOT_FOUND, "{}", refused.text);
    assert_eq!(node_claims(&boxd).len(), 2);
}

/// A machine the old path made for member `a` and put to sleep: its
/// name, how it is, its tenant, and the calls so far.
async fn sleeping(
    world: &World,
    memory: &MemoryMakings,
    boxd: &FakeBoxd,
    req: &Value,
) -> (String, aura_api::cloud_hubs::Vm, aura_db::Tenant, usize) {
    assert_eq!(world.post_json(VMS, req).await.status, StatusCode::OK);
    let name = req["name"].as_str().unwrap().to_owned();
    let hibernate = json!({"action":"hibernate","name":name});
    assert_eq!(
        world.post_json(VMS, &hibernate).await.status,
        StatusCode::OK
    );
    let before = boxd.state().machines[&name].clone();
    (
        name,
        before,
        memory.reserved_tenants()[0],
        boxd.calls().len(),
    )
}

/// Since call `from`, the machine `name` of `generation` was only read.
fn only_read(boxd: &FakeBoxd, from: usize, name: &str, generation: &str) {
    for call in &boxd.calls()[from..] {
        if call.split_whitespace().any(|word| word == name) {
            assert!(
                call.starts_with("GetVm ") || call.starts_with("RunnerInstance "),
                "{call}"
            );
        }
        assert!(!call.contains(generation), "{call}");
    }
}

/// EXP294's case, and the production refusal of ENG288's smoke run: a
/// sleeping machine the old path made has a reservation and no launch. A
/// launch for another member of the same user now gets a new machine,
/// with no grant, instead of `CAPACITY_EXHAUSTED`. That launch, its own
/// member's start, a list and the new machine's cleanup leave the
/// sleeping machine and its row as they were, and nothing is run on it.
#[tokio::test]
async fn a_sleeping_machine_of_the_old_path_is_left_as_it_was() {
    let memory = Arc::new(MemoryMakings::default());
    let (_blob, world, boxd, req) = linked_with(Arc::clone(&memory)).await;
    authorize(&world);
    let (name, before, tenant, calls) = sleeping(&world, &memory, &boxd, &req).await;
    let rows = format!("{:?}", memory.vm_slots(tenant).await.unwrap());
    let token = NodeToken::from_bytes([9; 32]);
    let started = world
        .post_json(LAUNCHES, &start_body('b', "key-b", &token))
        .await;
    assert_eq!(started.status, StatusCode::OK, "{}", started.text);
    let own = world
        .post_json(LAUNCHES, &start_body('a', "key-a", &token))
        .await;
    assert_eq!(own.code(), "MEMBER_ALREADY_PLACED", "{}", own.text);
    let id = started.json()["id"].as_str().unwrap().to_owned();
    let ready = run(&world, &id, &token).await;
    assert_eq!(ready["state"], "ready_server", "{ready}");
    assert_eq!(
        ready["machine"]["name"],
        format!("{name}-1"),
        "a new machine"
    );
    assert!(boxd
        .calls()
        .contains(&format!("BuildMachine {name}-1 snapshot:1")));
    let listed = world
        .post_json(VMS, &json!({"action":"list","name":""}))
        .await;
    assert_eq!(old_list(&listed.json()).len(), 2);
    world
        .send("DELETE", &format!("{LAUNCHES}/{id}"), true, None)
        .await;
    assert_eq!(
        boxd.state().machines[&name],
        before,
        "the sleeping machine is as it was"
    );
    assert_eq!(
        format!("{:?}", memory.vm_slots(tenant).await.unwrap()),
        rows,
        "and its row"
    );
    let generation = memory.vm_slots(tenant).await.unwrap()[0].generation.clone();
    only_read(&boxd, calls, &name, &generation);
}

/// A launched machine sleeps and wakes through its launch, and the old
/// path sees it asleep and awake.
#[tokio::test]
async fn a_launched_machine_sleeps_and_wakes_through_its_launch() {
    let memory = Arc::new(MemoryMakings::default());
    let (_blob, world, boxd, _req) = linked_with(Arc::clone(&memory)).await;
    authorize(&world);
    let token = NodeToken::from_bytes([9; 32]);
    let started = world
        .post_json(LAUNCHES, &start_body('a', "key-1", &token))
        .await;
    let id = started.json()["id"].as_str().unwrap().to_owned();
    assert_eq!(run(&world, &id, &token).await["state"], "ready_server");
    let ready = json!({"protocol": 1, "commit": "c".repeat(40)});
    world
        .post_json(&format!("{LAUNCHES}/{id}/ready"), &ready)
        .await;
    let lifecycle = json!({"protocol": 1});
    let slept = world
        .post_json(&format!("{LAUNCHES}/{id}/sleep"), &lifecycle)
        .await;
    assert_eq!(slept.json()["state"], "sleeping", "{}", slept.text);
    let listed = world
        .post_json(VMS, &json!({"action":"list","name":""}))
        .await;
    assert_eq!(listed.json()["machines"][0]["status"], "hibernated");
    let woken = world
        .post_json(&format!("{LAUNCHES}/{id}/wake"), &lifecycle)
        .await;
    assert_eq!(woken.json()["state"], "pending", "{}", woken.text);
    assert_eq!(run(&world, &id, &token).await["state"], "ready");
    let listed = world
        .post_json(VMS, &json!({"action":"list","name":""}))
        .await;
    assert_eq!(listed.json()["machines"][0]["status"], "running");
    assert_eq!(
        boxd.calls()
            .iter()
            .filter(|c| c.starts_with("StartVm"))
            .count(),
        1
    );
}

/// Without a GitHub link, an account launches only once an operator has
/// granted it a slot: before, `start` is refused as `ACCESS_DENIED`
/// naming the grant, and boxd is asked nothing. No env setting is read.
#[tokio::test]
async fn a_slot_grant_lets_an_unlinked_account_launch() {
    let blob = FakeBlob::start(Mode::Works).await;
    let memory = Arc::new(MemoryMakings::default());
    let (world, boxd) = with_makings(
        false,
        false,
        None,
        Some(blob.store(Duration::from_secs(2))),
        Arc::clone(&memory),
    )
    .await;
    world.state().await;
    image(&blob, &boxd, SHA);
    let pin = world
        .post_json(VMS, &json!({"action":"select"}))
        .await
        .json();
    boxd.state().claim_reply = Some(
        json!({"node_id":"{machine}","build":pin["build"],"port":8080,"protocol":2,"sealed":0})
            .to_string(),
    );
    let token = NodeToken::from_bytes([9; 32]);
    let before = boxd.calls();
    let refused = world
        .post_json(LAUNCHES, &start_body('a', "key-1", &token))
        .await;
    assert_eq!(refused.code(), "ACCESS_DENIED", "{}", refused.text);
    assert!(refused.json()["error"]["message"]
        .as_str()
        .unwrap()
        .contains("no cloud VM slot grant"));
    assert_eq!(boxd.calls(), before);
    memory.grant_slots(world.tenant(), vec![1]);
    let started = world
        .post_json(LAUNCHES, &start_body('a', "key-2", &token))
        .await;
    assert_eq!(started.status, StatusCode::OK, "{}", started.text);
    let id = started.json()["id"].as_str().unwrap().to_owned();
    assert_eq!(run(&world, &id, &token).await["state"], "ready_server");
}
