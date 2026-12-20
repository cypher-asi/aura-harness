//! Replace only the hub. The same listener, hosted member and node survive.
//!
//! The save is the hub's own: it reads the work off this node's file and
//! patch routes and pushes it from the project (`hub/checkpoint/carried.rs`
//! in aura-engine-cloud). The restore is the node's, through the test
//! broker, so a checkpoint the hub carried is one a node restores.
use super::*;
use crate::gateway::{create_router, RouterState};
use aura_core_protocol::cloud::NodeClaim;
use aura_engine_cloud::{
    fleet::CLAIM_COMMAND,
    hub::{test_support, CloudHub, Owner, PlacedAgent},
    names, ExecOutput, FakeProvider, MachineInfo, MachineStatus,
};
use aura_store_db::RocksStore;
use std::{sync::Arc, time::Duration};
use tokio::net::{TcpListener, UnixListener};

const LIMIT: Duration = Duration::from_secs(20);

fn fleet(state: RouterState, origin: &str) -> FakeProvider {
    let fake = FakeProvider::new();
    fake.insert_machine(MachineInfo {
        id: "vm-1".into(),
        name: NODE.into(),
        status: MachineStatus::Running,
        region: String::new(),
        vcpu: 4,
        memory_bytes: 0,
        disk_bytes: 0,
        domain: origin.into(),
        public_ip: String::new(),
        ssh_port: 0,
        isolated: true,
        shared: false,
        labels: [
            (names::LABEL_AGENT.into(), MEMBER.into()),
            (names::LABEL_OWNER.into(), names::owner_tag(&Owner::Local)),
        ]
        .into(),
        source: None,
        created_ms: 0,
        boot_ms: 0,
        last_connected_ms: 0,
    });
    fake.on_exec(Arc::new(move |_, command, stdin| {
        assert_eq!(command, CLAIM_COMMAND);
        let mut claim: NodeClaim = serde_json::from_slice(stdin.unwrap()).unwrap();
        assert_eq!(claim.node_id, NODE);
        claim.role = Some(NodeRole::Agent);
        claim.owner = Some("0123abcd".into());
        claim.expires_in_secs = Some(600);
        let reply = state.cloud.apply_claim(claim, 8080);
        ExecOutput {
            stdout: serde_json::to_vec(&reply).unwrap(),
            ..ExecOutput::default()
        }
    }));
    fake
}

fn placement(root: &Path) -> PlacedAgent {
    PlacedAgent {
        zns: "0://scout".into(),
        name: "scout".into(),
        code: None,
        project: "p1".into(),
        project_dir: root.to_owned(),
        machine: NODE.into(),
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

/// The project on the user's computer: the clone the hub saves from.
fn project(home: &Path) -> std::path::PathBuf {
    home.join("project")
}

async fn open(home: &Path, fake: &FakeProvider, first: bool) -> Arc<CloudHub> {
    let store = RocksStore::open(home.join("hub-db"), false).unwrap();
    let hub = test_support::managed_work_hub(home, Arc::new(store), fake.clone()).unwrap();
    let placed = placement(&project(home));
    if first {
        test_support::insert_placement(&hub, MEMBER.into(), placed.clone());
    }
    assert_eq!(
        hub.placed_agent(AgentId::from_hex(MEMBER).unwrap()),
        Some(placed)
    );
    hub.fleet()
        .adopt(MEMBER, "0://scout", "p1", NODE, ("", vec![]), None)
        .await
        .unwrap();
    hub.fleet().claim(MEMBER, &[]).await.unwrap();
    hub
}

fn prepare(f: &Fixture) -> String {
    fs::write(f.ws.join("committed"), "draft").unwrap();
    git(&f.ws, &["add", "committed"]);
    git(&f.ws, &["commit", "-m", "local draft"]);
    fs::write(f.ws.join("tracked"), b"edited\n").unwrap();
    fs::write(f.ws.join("new.txt"), b"unsaved\0bytes").unwrap();
    git(&f.ws, &["rev-parse", "HEAD"])
}

async fn inspect(hub: &CloudHub, agent: AgentId, root: &Path) {
    let work = hub.unsaved_work(agent, LIMIT).await.unwrap();
    assert!(work.checked, "{:?}", work.unchecked_why);
    assert_eq!(work.reachable, Some(true));
    assert_eq!(work.uncommitted, [" M tracked", "?? new.txt"]);
    assert_eq!(work.unpushed, [git(root, &["log", "-1", "--oneline"])]);
}

async fn reject_stale_claim(origin: &str, token: &str) {
    let denied = reqwest::Client::builder()
        .no_proxy()
        .timeout(LIMIT)
        .build()
        .unwrap()
        .post(format!("{origin}{WORK_PATH}"))
        .bearer_auth(token)
        .json(&json!({"operation":"inspect","member":MEMBER}))
        .send()
        .await
        .unwrap();
    assert_eq!(denied.status(), StatusCode::UNAUTHORIZED);
}

async fn round_trip(f: &Fixture, home: &Path, fake: &FakeProvider, origin: &str) {
    let agent = AgentId::from_hex(MEMBER).unwrap();
    git(home, &["clone", f.remote.to_str().unwrap(), "project"]);
    let head = prepare(f);
    let hub = open(home, fake, true).await;
    inspect(&hub, agent, &f.ws).await;
    let stale = hub.fleet().node_token(MEMBER).unwrap();
    drop(hub);
    let hub = open(home, fake, false).await;
    reject_stale_claim(origin, stale.expose()).await;
    inspect(&hub, agent, &f.ws).await;
    let saved = hub.checkpoint_work(agent, 1, false, LIMIT).await.unwrap();
    assert_eq!(saved.refname, REFERENCE);
    assert_eq!(saved.sha, git(&f.remote, &["rev-parse", REFERENCE]));
    assert_eq!(
        head,
        git(&f.remote, &["rev-parse", &format!("{REFERENCE}^1")])
    );
    assert_eq!(git(&project(home), &["status", "--porcelain"]), "");
    drop(hub);
    let hub = open(home, fake, false).await;
    assert_eq!(
        hub.restore_work(agent, LIMIT).await.state,
        RestoreState::RefusedDirty
    );
    inspect(&hub, agent, &f.ws).await;
    let source = home.join("preserved");
    fs::rename(&f.ws, &source).unwrap();
    git(
        home,
        &["clone", f.remote.to_str().unwrap(), f.ws.to_str().unwrap()],
    );
    assert_ne!(git(&f.ws, &["rev-parse", "HEAD"]), head);
    let restored = hub.restore_work(agent, LIMIT).await;
    assert_eq!(restored.state, RestoreState::Restored);
    assert_eq!(restored.sha, Some(saved.sha));
    for root in [&source, &f.ws] {
        assert_eq!(git(root, &["rev-parse", "HEAD"]), head);
        assert_eq!(fs::read(root.join("committed")).unwrap(), b"draft");
        assert_eq!(fs::read(root.join("tracked")).unwrap(), b"edited\n");
        assert_eq!(fs::read(root.join("new.txt")).unwrap(), b"unsaved\0bytes");
    }
}

#[tokio::test]
async fn managed_work_survives_hub_replacement() {
    let f = Fixture::new();
    let home = f.ws.parent().unwrap();
    let socket = home.join("broker");
    let broker = UnixListener::bind(&socket).unwrap();
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let origin = format!("http://{}", listener.local_addr().unwrap());
    let state = cloud_state_in(home, Some(f.ws.clone()));
    state.cloud.host(AgentId::from_hex(MEMBER).unwrap());
    let fake = fleet(state.clone(), &origin);
    let router = create_router(state).layer(axum::Extension(socket));
    tokio::select! {
        result = axum::serve(listener, router) => panic!("node stopped: {result:?}"),
        () = async { loop { fixture::serve(&broker, &f.remote, Fault::None).await; } } => unreachable!(),
        result = tokio::time::timeout(LIMIT * 3, round_trip(&f, home, &fake, &origin)) => result.unwrap(),
    }
}
