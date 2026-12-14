//! A hub that can't ask boxd about a placed agent's machine at start
//! keeps the agent placed: it takes the same machine back once boxd
//! answers, and never runs the agent here, makes it a new machine or
//! destroys the old one in between. Only boxd saying the machine is gone,
//! or the provider refusing it for good (aura-api's managed fleet outside
//! the user's roster), brings the agent back here, and neither holds up
//! the agents after it.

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

/// `agent`'s machine as boxd lists it, labelled as this install's.
fn insert_machine(hub: &CloudHub, fake: &FakeProvider, agent: AgentId) {
    insert_machine_in(hub, fake, agent, "");
}

/// [`insert_machine`], made in boxd's `region`.
fn insert_machine_in(hub: &CloudHub, fake: &FakeProvider, agent: AgentId, region: &str) {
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
        region: region.into(),
        vcpu: 4,
        memory_bytes: 0,
        disk_bytes: 0,
        domain: format!("{MACHINE}.boxd.sh"),
        public_ip: String::new(),
        ssh_port: 0,
        isolated: true,
        shared: false,
        labels,
        source: None,
        created_ms: 0,
        boot_ms: 0,
        last_connected_ms: now_ms(),
    });
}

/// A hub restarted with `agent` placed on [`MACHINE`].
/// [`restart_placed`], with the region its placement keeps.
async fn restart_placed_in(hub: &Arc<CloudHub>, agent: AgentId, region: Option<&str>) {
    let placed = PlacedAgent {
        region: region.map(str::to_string),
        ..placed()
    };
    hub.placements.lock().agents.insert(agent.to_hex(), placed);
    hub.start(&HashSet::from([agent.to_hex()])).await;
}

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

#[tokio::test]
async fn a_machine_the_provider_refuses_for_good_brings_the_agent_back_here_without_destroying_it()
{
    let (hub, fake, _dir) = hub();
    let agent = AgentId::generate();
    insert_machine(&hub, &fake, agent);
    fake.deny_machine(MACHINE);

    tokio::time::timeout(
        std::time::Duration::from_secs(5),
        restart_placed(&hub, &fake, agent).await,
    )
    .await
    .expect("a refusal for good doesn't hold up startup")
    .unwrap();

    assert!(!hub.is_placed(agent), "kept a placement no one serves");
    assert!(fake.machine(MACHINE).is_some(), "the machine was destroyed");
    assert!(fake.calls_matching("Destroy").is_empty());
    let home = hub.take_brought_home();
    assert_eq!(home.len(), 1);
    assert_eq!(home[0].agent, agent);
    assert!(home[0].why.contains("can't be reached"), "{}", home[0].why);
    assert!(hub.take_brought_home().is_empty(), "told twice");
    hub.shutdown();
}

#[tokio::test]
async fn a_refused_machine_does_not_hold_up_the_agents_after_it() {
    let (hub, fake, _dir) = hub();
    let refused = AgentId::new([1; 32]);
    let gone = AgentId::new([2; 32]);
    insert_machine(&hub, &fake, refused);
    fake.deny_machine(MACHINE);
    for agent in [refused, gone] {
        let placed = PlacedAgent {
            machine: if agent == refused {
                MACHINE.into()
            } else {
                "aura-gone-2".into()
            },
            ..placed()
        };
        hub.placements.lock().agents.insert(agent.to_hex(), placed);
    }

    let keep = HashSet::from([refused.to_hex(), gone.to_hex()]);
    tokio::time::timeout(std::time::Duration::from_secs(5), hub.start(&keep))
        .await
        .expect("startup finished");

    assert!(!hub.is_placed(refused));
    assert!(!hub.is_placed(gone));
    assert!(!fake.calls_matching("Get(aura-gone-2").is_empty());
    let mut home: Vec<AgentId> = hub.take_brought_home().iter().map(|h| h.agent).collect();
    home.sort_by_key(AgentId::to_hex);
    assert_eq!(home, [refused, gone]);
    hub.shutdown();
}

#[tokio::test]
async fn recalling_from_a_refused_machine_uses_the_copy_here_and_destroys_nothing() {
    let (hub, fake, _dir) = hub();
    let agent = AgentId::generate();
    insert_machine(&hub, &fake, agent);
    fake.deny_machine(MACHINE);
    hub.placements
        .lock()
        .agents
        .insert(agent.to_hex(), placed());

    hub.recall(agent, "test", &BootReporter::none())
        .await
        .expect("a refused machine is recalled from the copy here");

    assert!(!hub.is_placed(agent));
    assert!(fake.machine(MACHINE).is_some(), "the machine was destroyed");
    assert!(fake.calls_matching("Destroy").is_empty());
    hub.shutdown();
}

#[tokio::test]
async fn a_wake_on_a_refused_machine_brings_the_agent_back_here() {
    let (hub, fake, dir) = hub();
    let agent = AgentId::generate();
    insert_machine(&hub, &fake, agent);
    fake.deny_machine(MACHINE);
    hub.placements
        .lock()
        .agents
        .insert(agent.to_hex(), placed());

    let woken = hub.wake(agent, &BootReporter::none()).await;

    assert!(woken.unwrap_err().is_permission_denied());
    assert!(!hub.is_placed(agent), "kept a placement no one serves");
    assert!(fake.machine(MACHINE).is_some(), "the machine was destroyed");
    assert!(fake.calls_matching("Destroy").is_empty());
    let home = hub.take_brought_home();
    assert_eq!(home.len(), 1);
    assert_eq!(home[0].agent, agent);
    let saved = std::fs::read_to_string(dir.path().join("cloud/placements.json")).unwrap();
    assert!(
        !saved.contains(&agent.to_hex()),
        "the placement file kept it"
    );
    hub.shutdown();
}

#[tokio::test]
async fn an_archived_agents_refused_machine_lets_its_placement_go_after_start() {
    let (hub, fake, dir) = hub();
    let agent = AgentId::generate();
    insert_machine(&hub, &fake, agent);
    fake.deny_machine(MACHINE);
    hub.placements
        .lock()
        .agents
        .insert(agent.to_hex(), placed());

    hub.start(&HashSet::new()).await;
    tokio::time::timeout(std::time::Duration::from_secs(5), async {
        while hub.is_placed(agent) {
            tokio::time::sleep(std::time::Duration::from_millis(10)).await;
        }
    })
    .await
    .expect("the placement was let go");

    assert!(
        hub.take_brought_home().is_empty(),
        "an archived agent isn't told"
    );
    let saved = std::fs::read_to_string(dir.path().join("cloud/placements.json")).unwrap();
    assert!(
        !saved.contains(&agent.to_hex()),
        "the placement file kept it"
    );
    hub.shutdown();
}

#[tokio::test]
async fn an_archived_agents_placement_stays_while_its_lookup_fails() {
    let (hub, fake, _dir) = hub();
    let agent = AgentId::generate();
    fake.refuse("GetVm");
    hub.placements
        .lock()
        .agents
        .insert(agent.to_hex(), placed());

    hub.start(&HashSet::new()).await;
    tokio::time::timeout(std::time::Duration::from_secs(5), async {
        while fake.calls_matching(&format!("Get({MACHINE}")).is_empty() {
            tokio::time::sleep(std::time::Duration::from_millis(10)).await;
        }
    })
    .await
    .expect("its machine was looked up");
    tokio::task::yield_now().await;

    assert!(hub.is_placed(agent), "a failed lookup let it go");
    hub.shutdown();
}

/// A hub over `fake` keeping its files in `dir`, whose cloud settings
/// name boxd's `region` for new machines, as `fake`'s client then asks.
fn hub_in_region(dir: &Path, db: &str, fake: &FakeProvider, region: &str) -> Arc<CloudHub> {
    let store: Arc<dyn Store> = Arc::new(RocksStore::open(dir.join(db), false).expect("open"));
    fake.set_region(region);
    let config = CloudConfig {
        region: Some(region.into()),
        ..CloudConfig::defaults()
    };
    CloudHub::new(
        config,
        store,
        dir.join("cloud"),
        Arc::new(fake.clone()),
        AuraBinary::Installed,
    )
    .expect("hub")
}

#[tokio::test]
async fn a_machine_in_a_region_the_settings_no_longer_name_is_taken_back() {
    let dir = tempfile::tempdir().expect("tempdir");
    let fake = FakeProvider::new();
    let hub = hub_in_region(dir.path(), "db", &fake, "sin");
    let agent = AgentId::generate();
    insert_machine_in(&hub, &fake, agent, "nyc");

    restart_placed_in(&hub, agent, Some("nyc")).await;

    assert!(hub.is_placed(agent), "a wrong-region lookup dropped it");
    let view = hub.fleet.view(&agent.to_hex()).expect("adopted");
    assert_eq!(view.machine.name, MACHINE);
    assert!(fake.calls_matching("Create").is_empty());
    assert!(fake.calls_matching("Destroy").is_empty());
    hub.shutdown();
}

#[tokio::test]
async fn a_placement_from_before_regions_finds_its_machine_in_the_home_region() {
    let dir = tempfile::tempdir().expect("tempdir");
    let fake = FakeProvider::new();
    let hub = hub_in_region(dir.path(), "db", &fake, "nyc");
    let agent = AgentId::generate();
    insert_machine_in(&hub, &fake, agent, "");

    restart_placed_in(&hub, agent, None).await;

    assert!(
        hub.is_placed(agent),
        "a lookup in the new region dropped it"
    );
    let placed = hub.placed_agent(agent).expect("placed");
    assert_eq!(placed.region.as_deref(), Some(""), "region not recorded");
    hub.shutdown();
}

#[tokio::test]
async fn a_hub_restarted_after_the_region_changed_keeps_the_agent_on_its_machine() {
    let dir = tempfile::tempdir().expect("tempdir");
    let fake = FakeProvider::new();
    let agent = AgentId::generate();
    let first = hub_in_region(dir.path(), "db", &fake, "nyc");
    insert_machine_in(&first, &fake, agent, "nyc");
    restart_placed_in(&first, agent, None).await;
    assert!(first.is_placed(agent));
    first.shutdown();

    // The settings now make machines in another region, and the new
    // hub's client has seen none.
    fake.forget_locations();
    let second = hub_in_region(dir.path(), "db2", &fake, "sin");
    second.start(&HashSet::from([agent.to_hex()])).await;

    assert!(second.is_placed(agent), "the restart dropped the placement");
    let view = second.fleet.view(&agent.to_hex()).expect("adopted");
    assert_eq!(view.machine.name, MACHINE);
    assert_eq!(view.machine.region, "nyc");
    assert!(fake.calls_matching("Create").is_empty());
    second.shutdown();
}

#[tokio::test]
async fn a_machine_gone_from_its_region_still_brings_the_agent_back_here() {
    let dir = tempfile::tempdir().expect("tempdir");
    let fake = FakeProvider::new();
    let hub = hub_in_region(dir.path(), "db", &fake, "sin");
    let agent = AgentId::generate();

    restart_placed_in(&hub, agent, Some("nyc")).await;

    assert!(
        !hub.is_placed(agent),
        "kept a placement on a missing machine"
    );
    hub.shutdown();
}
