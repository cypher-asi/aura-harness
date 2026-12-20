use super::*;
use crate::hub::PlacedAgent;
use crate::snapshots::AuraBinary;
use crate::FakeProvider;
use aura_core_types::AgentId;
use axum::{extract::Path, routing::post, Json, Router};
use serde_json::{json, Value};
use tokio::sync::mpsc::UnboundedReceiver;

/// The fixture session's slot 0 (`runner_fixture` signs in as `test`).
fn base() -> String {
    let hash = blake3::hash(b"aura-owner:zid:test").to_hex();
    format!("aura-vm-{}", &hash[..32])
}

fn machine(name: &str, agent: Option<&str>, held_here: bool) -> AccountMachine {
    AccountMachine {
        name: name.into(),
        status: MachineStatus::Hibernated,
        agent: agent.map(Into::into),
        role: None,
        held_here,
    }
}

#[test]
fn only_a_listed_slot_of_the_owner_with_no_agent_and_not_held_may_be_destroyed() {
    let base = base();
    let nth = |n: u8| format!("{base}-{n}");
    let listed = [
        machine(&base, None, false),
        machine(&nth(1), Some("1a2b3c4d5e6f"), false),
        machine(&nth(2), None, true),
    ];
    let owner = Some(base.as_str());
    let check = |name: &str, owner, moving| check_agentless(name, owner, &listed, moving);
    assert_eq!(
        check(&base, owner, false),
        Ok(()),
        "agentless sleeping slot 0"
    );
    let agent = Err(Refusal::HasAgent("1a2b3c4d5e6f".into()));
    assert_eq!(check(&nth(1), owner, false), agent, "an agent on it");
    assert_eq!(check(&nth(2), owner, false), Err(Refusal::HeldHere));
    assert_eq!(check(&nth(3), owner, false), Err(Refusal::NotListed));
    let other = "aura-vm-0123456789abcdef0123456789abcdef";
    assert_eq!(check(other, owner, false), Err(Refusal::NotYours));
    assert_eq!(check("aura-re36-aa", owner, false), Err(Refusal::NotYours));
    assert_eq!(check(&base, None, false), Err(Refusal::SignedOut));
    assert_eq!(check(&base, owner, true), Err(Refusal::Moving));
}

fn info(labels: &std::collections::BTreeMap<String, String>) -> MachineInfo {
    MachineInfo {
        id: "aura-vm-a".into(),
        name: "aura-vm-a".into(),
        labels: labels.clone(),
        domain: String::new(),
        region: String::new(),
        status: MachineStatus::Hibernated,
        isolated: true,
        shared: false,
        vcpu: 2,
        memory_bytes: 8 << 30,
        disk_bytes: 0,
        public_ip: String::new(),
        ssh_port: 0,
        source: None,
        created_ms: 0,
        boot_ms: 0,
        last_connected_ms: 0,
    }
}

#[test]
fn an_empty_agent_label_is_no_agent_and_a_kept_machine_has_one() {
    let mut labels = std::collections::BTreeMap::new();
    labels.insert(LABEL_AGENT.to_string(), " ".to_string());
    let empty = AccountMachine::new(info(&labels), &HashSet::new());
    assert!(empty.agent.is_none() && empty.may_destroy());
    labels.insert(LABEL_AGENT.to_string(), "ab".repeat(32));
    labels.insert(LABEL_ROLE.to_string(), "kept".to_string());
    let kept = AccountMachine::new(info(&labels), &HashSet::new());
    assert_eq!(kept.role.as_deref(), Some("kept"));
    assert!(!kept.may_destroy());
    let held = AccountMachine::new(
        info(&Default::default()),
        &HashSet::from(["aura-vm-a".into()]),
    );
    assert!(held.held_here && !held.may_destroy());
}

fn slot(name: &str, labels: &Value) -> Value {
    json!({"name": name, "status": "hibernated", "labels": labels,
           "region": "test", "domain": format!("{name}.example.invalid")})
}

type Calls = UnboundedReceiver<(String, Value)>;

/// A managed hub whose API lists slot 0 with no agent, slot 1 with one
/// and slot 2 with none, recording every request.
async fn account_hub() -> (
    Arc<CloudHub>,
    Calls,
    tokio::task::JoinHandle<()>,
    tempfile::TempDir,
) {
    let base = base();
    let listed = json!({"machines": [
        slot(&base, &json!({})),
        slot(
            &format!("{base}-1"),
            &json!({"aura.agent": "ab".repeat(32), "aura.role": "agent"}),
        ),
        slot(&format!("{base}-2"), &json!({})),
    ]});
    let (tx, calls) = tokio::sync::mpsc::unbounded_channel();
    let app = Router::new().route(
        "/v1/cloud/{service}",
        post(
            move |Path(service): Path<String>, Json(body): Json<Value>| async move {
                let answer = if body["action"] == "list" {
                    listed.clone()
                } else {
                    json!({"machines": []})
                };
                tx.send((service, body)).unwrap();
                Json(answer)
            },
        ),
    );
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let origin = format!("http://{}", listener.local_addr().unwrap());
    let server = tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });
    let dir = tempfile::tempdir().unwrap();
    let store = aura_store_db::RocksStore::open(dir.path().join("db"), false).unwrap();
    let mut hub = CloudHub::new(
        aura_config::CloudConfig::defaults(),
        Arc::new(store),
        dir.path().join("cloud"),
        Arc::new(FakeProvider::new()),
        AuraBinary::Installed,
    )
    .unwrap();
    let provider = crate::managed::runner_fixture(&dir, &origin);
    Arc::get_mut(&mut hub).unwrap().managed = Some(Arc::new(provider));
    (hub, calls, server, dir)
}

fn placed_on(machine: &str) -> PlacedAgent {
    PlacedAgent {
        zns: "0://gone".into(),
        name: "gone".into(),
        code: None,
        project: "p1".into(),
        project_dir: std::env::temp_dir(),
        machine: machine.into(),
        region: None,
        owner: None,
        owner_name: None,
        branch: None,
        repo: None,
        fetched_tip: None,
        children: Vec::new(),
        turn: None,
        slept_ms: None,
    }
}

fn actions(calls: &mut Calls) -> Vec<(String, Value)> {
    std::iter::from_fn(|| calls.try_recv().ok()).collect()
}

fn list() -> (String, Value) {
    ("vms".into(), json!({"action": "list", "name": ""}))
}

#[tokio::test]
async fn the_list_names_each_machines_agent_and_whether_it_is_held() {
    let (hub, mut calls, server, _dir) = account_hub().await;
    let base = base();
    let held = format!("{base}-2");
    hub.placements
        .lock()
        .offline
        .insert("cd".repeat(32), placed_on(&held));
    let machines = hub.account_machines().await.unwrap();
    let may: Vec<bool> = machines.iter().map(AccountMachine::may_destroy).collect();
    assert_eq!(may, [true, false, false]);
    assert_eq!(machines[1].agent, Some("ab".repeat(32)));
    assert!(machines[2].held_here);
    assert_eq!(actions(&mut calls), [list()]);
    server.abort();
}

#[tokio::test]
async fn only_the_agentless_machine_gets_a_destroy_request() {
    let (hub, mut calls, server, _dir) = account_hub().await;
    let base = base();
    hub.placements
        .lock()
        .agents
        .insert("cd".repeat(32), placed_on(&format!("{base}-2")));
    for refused in [
        format!("{base}-1"),
        format!("{base}-2"),
        format!("{base}-3"),
    ] {
        let err = hub.destroy_agentless_machine(&refused).await.unwrap_err();
        assert!(err.to_string().contains(&refused), "{err}");
    }
    let foreign = hub
        .destroy_agentless_machine("aura-re36-aa")
        .await
        .unwrap_err();
    assert!(matches!(foreign, CloudError::BadState { .. }), "{foreign}");
    assert_eq!(actions(&mut calls), [list(), list(), list()]);

    let unlisted = format!("{base}-3");
    let gone = hub.destroy_agentless_machine(&unlisted).await.unwrap_err();
    assert_eq!(
        gone.to_string(),
        format!(
            "{unlisted} isn't in your account's machine list, so it is already gone, or it \
             still exists without a reservation, which only Aura support can clear"
        )
    );
    assert_eq!(actions(&mut calls), [list()], "no destroy request");

    let moving = hub.lock_transfer(AgentId::new([1; 32])).unwrap();
    let err = hub.destroy_agentless_machine(&base).await.unwrap_err();
    assert!(err.to_string().contains("moving"), "{err}");
    drop(moving);
    assert_eq!(actions(&mut calls), [list()]);

    hub.destroy_agentless_machine(&base).await.unwrap();
    let destroy = ("vms".into(), json!({"action": "destroy", "name": base}));
    assert_eq!(actions(&mut calls), [list(), destroy]);
    server.abort();
}

#[tokio::test]
async fn a_hub_without_the_account_fleet_lists_and_destroys_nothing() {
    let dir = tempfile::tempdir().unwrap();
    let store = aura_store_db::RocksStore::open(dir.path().join("db"), false).unwrap();
    let hub = CloudHub::new(
        aura_config::CloudConfig::defaults(),
        Arc::new(store),
        dir.path().join("cloud"),
        Arc::new(FakeProvider::new()),
        AuraBinary::Installed,
    )
    .unwrap();
    assert!(hub.account_machines().await.is_err());
    assert!(hub.destroy_agentless_machine(&base()).await.is_err());
}
