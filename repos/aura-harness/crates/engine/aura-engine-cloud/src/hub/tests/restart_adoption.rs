//! A hub that can't ask boxd about a placed agent's machine at start
//! keeps the agent placed: it takes the same machine back once boxd
//! answers, and never runs the agent here, makes it a new machine or
//! destroys the old one in between. Only boxd saying the machine is gone
//! brings the agent back here.

use super::reconnects::answer_claims;
use super::*;
use crate::{MachineInfo, MachineStatus};

const MACHINE: &str = "aura-scout-1";

fn placed() -> PlacedAgent {
    PlacedAgent {
        zns: "0://scout".into(),
        name: "scout".into(),
        code: None,
        project: "p1".into(),
        project_dir: std::env::temp_dir(),
        machine: MACHINE.into(),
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

/// `agent`'s machine as boxd lists it, labelled as this install's.
fn insert_machine(hub: &CloudHub, fake: &FakeProvider, agent: AgentId) {
    let install = hub.placements.lock().install.clone();
    let labels = [
        (names::LABEL_INSTALL, install),
        (names::LABEL_ROLE, names::ROLE_AGENT.to_string()),
        (names::LABEL_AGENT, agent.to_hex()),
    ]
    .into_iter()
    .map(|(key, value)| (key.to_string(), value))
    .collect();
    fake.insert_machine(MachineInfo {
        id: format!("vm-{MACHINE}"),
        name: MACHINE.into(),
        status: MachineStatus::Running,
        region: String::new(),
        vcpu: 4,
        memory_bytes: 0,
        disk_bytes: 0,
        domain: format!("{MACHINE}.boxd.sh"),
        public_ip: String::new(),
        ssh_port: 0,
        isolated: true,
        labels,
        source: None,
        created_ms: 0,
        boot_ms: 0,
        last_connected_ms: now_ms(),
    });
}

/// A hub restarted with `agent` placed on [`MACHINE`].
async fn restart_placed(
    hub: &Arc<CloudHub>,
    fake: &FakeProvider,
    agent: AgentId,
) -> tokio::task::JoinHandle<()> {
    hub.placements
        .lock()
        .agents
        .insert(agent.to_hex(), placed());
    let keep = HashSet::from([agent.to_hex()]);
    let hub = Arc::clone(hub);
    let startup = tokio::spawn(async move { hub.start(&keep).await });
    tokio::time::timeout(std::time::Duration::from_secs(1), async {
        while fake.calls_matching(&format!("Get({MACHINE}")).is_empty() {
            tokio::task::yield_now().await;
        }
    })
    .await
    .expect("startup looked up the persisted machine");
    startup
}

#[tokio::test]
async fn a_lookup_that_times_out_at_start_keeps_the_agent_on_its_machine() {
    let (hub, fake, _dir) = hub();
    let agent = AgentId::generate();
    insert_machine(&hub, &fake, agent);
    fake.refuse("GetVm");

    let startup = restart_placed(&hub, &fake, agent).await;
    assert!(!startup.is_finished(), "startup waits for cloud recovery");

    assert!(
        hub.is_placed(agent),
        "a failed lookup dropped the placement"
    );
    assert!(hub.fleet.view(&agent.to_hex()).is_none());
    assert!(fake.machine(MACHINE).is_some(), "the machine was destroyed");
    assert!(fake.calls_matching("Destroy").is_empty());
    hub.shutdown();
    startup.await.unwrap();
}

#[tokio::test]
async fn work_while_boxd_still_times_out_fails_without_moving_the_agent() {
    let (hub, fake, _dir) = hub();
    let agent = AgentId::generate();
    insert_machine(&hub, &fake, agent);
    fake.refuse("GetVm");
    let startup = restart_placed(&hub, &fake, agent).await;

    let woken = hub.wake(agent, &BootReporter::none()).await;
    let recalled = hub.recall(agent, "test", &BootReporter::none()).await;

    assert!(woken.is_err(), "woke a machine boxd never reported");
    assert!(recalled.is_err(), "recalled as if the machine were gone");
    assert!(hub.is_placed(agent));
    assert!(fake.machine(MACHINE).is_some());
    assert!(fake.calls_matching("Create").is_empty());
    hub.shutdown();
    startup.await.unwrap();
}

#[tokio::test]
async fn the_next_wake_after_boxd_answers_takes_back_the_same_machine() {
    let (hub, fake, _dir) = hub();
    let claims = answer_claims(&fake, false);
    let agent = AgentId::generate();
    insert_machine(&hub, &fake, agent);
    fake.refuse("GetVm");
    let startup = restart_placed(&hub, &fake, agent).await;

    fake.allow("GetVm");
    hub.wake(agent, &BootReporter::none())
        .await
        .expect("wake once boxd answers");

    let view = hub.fleet.view(&agent.to_hex()).expect("adopted");
    assert_eq!(view.machine.name, MACHINE);
    assert!(hub.is_placed(agent));
    assert!(claims.load(std::sync::atomic::Ordering::SeqCst) > 0);
    assert!(
        fake.calls_matching("Create").is_empty(),
        "made a new machine"
    );
    assert_eq!(fake.machine_names(), [MACHINE]);
    hub.shutdown();
    startup.await.unwrap();
}

#[tokio::test]
async fn a_machine_boxd_reports_gone_at_start_brings_the_agent_back_here() {
    let (hub, fake, _dir) = hub();
    let agent = AgentId::generate();

    restart_placed(&hub, &fake, agent).await.await.unwrap();

    assert!(
        !hub.is_placed(agent),
        "kept a placement on a missing machine"
    );
    assert_eq!(fake.calls_matching(&format!("Get({MACHINE}")).len(), 1);
    hub.shutdown();
}
