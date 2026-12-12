//! With `AURA_BUILD_SOURCE=cloud`, a hub build no runner cache holds is
//! pushed once into an awake runner's cache and every new machine
//! fetches it there: N machines, one upload. Anything that stops the
//! push or the fetch gives the machine today's upload.

use super::*;
use crate::build_cache::intake::{incoming_manifest, incoming_packed, PushedManifest};
use crate::build_cache::{capability, sha256_hex, BuildRecord, CacheIndex};
use crate::fleet::build_upload::{unpack, STAGED_PACKED};
use crate::provider::MachineInfo;
use crate::queue_runner::{LABEL_REPO, ROLE_QUEUE_RUNNER};
use aura_config::BuildSource;

const BUILD: &[u8] = b"the hub's aura, built on a dirty tree";
const RUNNER: &str = "aura-queue-r1";
const CACHE: &str = "/home/boxd/aura-queue/abcd1234/builds";
const KEY: [u8; 32] = [3; 32];

/// An awake runner of this install, its cache with a key.
fn runner(fake: &FakeProvider) {
    let labels = [
        (crate::names::LABEL_ROLE, ROLE_QUEUE_RUNNER),
        (LABEL_INSTALL, "inst-1"),
        (LABEL_REPO, "abcd1234"),
    ]
    .into_iter()
    .map(|(k, v)| (k.to_string(), v.to_string()))
    .collect();
    fake.insert_machine(MachineInfo {
        id: "vm-q".into(),
        name: RUNNER.into(),
        status: MachineStatus::Running,
        region: String::new(),
        vcpu: 8,
        memory_bytes: 0,
        disk_bytes: 0,
        domain: format!("{RUNNER}.boxd.sh"),
        public_ip: String::new(),
        ssh_port: 0,
        isolated: false,
        shared: false,
        labels,
        source: None,
        created_ms: 0,
        boot_ms: 0,
        last_connected_ms: 0,
    });
    fake.put_file(
        RUNNER,
        &format!("{CACHE}/key"),
        hex::encode(KEY).into_bytes(),
    );
}

/// How the runner answers.
#[derive(Clone, Copy)]
struct Runner {
    /// Its node takes pushed builds (has the incoming folder)
    takes_pushes: bool,
    /// The fetch command's exit code
    fetch_exit: i32,
}

const WORKING: Runner = Runner {
    takes_pushes: true,
    fetch_exit: 0,
};

/// The stdin of each fetch a machine ran.
type Fetches = Arc<Mutex<Vec<Vec<u8>>>>;

/// A fleet with `source` whose provider answers as `runner` says; the
/// fetches' stdin, one per fetch.
fn fleet_with(source: BuildSource, runner: Runner) -> (Arc<VmFleet>, FakeProvider, Fetches) {
    let fake = FakeProvider::new();
    let fetches = Arc::new(Mutex::new(Vec::new()));
    let seen = Arc::clone(&fetches);
    fake.on_exec(Arc::new(move |machine, command, stdin| {
        if command == CLAIM_COMMAND {
            let claim: NodeClaim =
                serde_json::from_slice(stdin.unwrap_or_default()).expect("claim");
            assert_eq!(claim.node_id, machine);
            return claimed(&claim, NODE_PROTOCOL);
        }
        let exit_code = if command.starts_with("test -d") {
            i32::from(!runner.takes_pushes)
        } else if command.contains("/v1/builds/") {
            seen.lock().push(stdin.unwrap_or_default().to_vec());
            runner.fetch_exit
        } else {
            0
        };
        let stdout = if exit_code == 3 {
            b"http 404".to_vec()
        } else {
            Vec::new()
        };
        crate::ExecOutput {
            exit_code,
            stdout,
            stderr: Vec::new(),
        }
    }));
    let mut settings = settings(Duration::from_secs(300));
    settings.build_source = source;
    let fleet = Arc::new(VmFleet::new(
        Arc::new(fake.clone()),
        Arc::new(MemoryLedger::default()),
        settings,
    ));
    (fleet, fake, fetches)
}

/// Boot `agent`'s machine, which gets [`BUILD`]; its name and the boot's
/// events.
async fn boot(fleet: &VmFleet, agent: &str) -> (String, Vec<BootEvent>) {
    let mut ask = request(agent, MachineOrigin::Fresh);
    ask.update_to = Some(BUILD.to_vec());
    let (reporter, mut rx) = BootReporter::channel();
    let view = fleet
        .provision_reported(ask, &reporter)
        .await
        .expect("a boot never fails for the cache");
    (view.machine.name, drain(&mut rx))
}

fn pushes(fake: &FakeProvider) -> usize {
    fake.calls_matching("Upload(")
        .iter()
        .filter(|call| call.contains("/incoming/") && call.ends_with(".gz)"))
        .count()
}

fn digest() -> String {
    crate::fleet::build_digest(BUILD)
}

#[tokio::test]
async fn three_machines_cost_one_push_and_fetch_it_from_the_runner() {
    let (fleet, fake, fetches) = fleet_with(BuildSource::Cloud, WORKING);
    runner(&fake);
    for agent in ["aa", "bb", "cc"] {
        let (machine, events) = boot(&fleet, agent).await;
        assert_eq!(
            fake.file(&machine, STAGED_PACKED),
            None,
            "nothing uploaded to {machine}"
        );
        assert_eq!(
            fact(&events, crate::fleet::build_fetch::BUILD_SOURCE_FACT),
            Some("runner cache (pushed)")
        );
    }
    assert_eq!(pushes(&fake), 1, "{:?}", fake.calls());
    let packed = fake
        .file(RUNNER, &format!("{CACHE}/{}", incoming_packed(&digest())))
        .expect("pushed");
    assert_eq!(unpack(&packed), BUILD);
    let manifest: PushedManifest = serde_json::from_slice(
        &fake
            .file(RUNNER, &format!("{CACHE}/{}", incoming_manifest(&digest())))
            .expect("manifest"),
    )
    .expect("json");
    assert_eq!(manifest.sha256, sha256_hex(BUILD));
    assert_eq!(manifest.packed_size, packed.len() as u64);
    let bearer = format!("Authorization: Bearer {}\n", capability(&KEY, &digest()));
    let fetches = fetches.lock();
    assert_eq!(fetches.len(), 3);
    assert!(fetches.iter().all(|stdin| stdin == bearer.as_bytes()));
}

#[tokio::test]
async fn local_builds_upload_to_each_machine_and_push_nothing() {
    let (fleet, fake, fetches) = fleet_with(BuildSource::Local, WORKING);
    runner(&fake);
    for agent in ["aa", "bb"] {
        let (machine, events) = boot(&fleet, agent).await;
        assert_eq!(
            unpack(&fake.file(&machine, STAGED_PACKED).expect("uploaded")),
            BUILD
        );
        assert_eq!(
            fact(&events, crate::fleet::build_fetch::BUILD_SOURCE_FACT),
            Some("upload")
        );
    }
    assert_eq!(pushes(&fake), 0);
    assert!(fetches.lock().is_empty());
}

#[tokio::test]
async fn a_runner_whose_aura_takes_no_pushes_gets_no_upload() {
    let (fleet, fake, _) = fleet_with(
        BuildSource::Cloud,
        Runner {
            takes_pushes: false,
            ..WORKING
        },
    );
    runner(&fake);
    let (machine, events) = boot(&fleet, "aa").await;
    assert!(
        fake.file(&machine, STAGED_PACKED).is_some(),
        "uploaded to the machine"
    );
    assert_eq!(pushes(&fake), 0, "nothing wasted on the runner");
    assert!(events.iter().any(|event| matches!(
        event,
        BootEvent::Log { line, .. } if line.contains("doesn't take pushed builds yet")
    )));
}

#[tokio::test]
async fn a_push_machines_cannot_fetch_is_not_pushed_again() {
    let (fleet, fake, _) = fleet_with(
        BuildSource::Cloud,
        Runner {
            fetch_exit: 3,
            ..WORKING
        },
    );
    runner(&fake);
    for agent in ["aa", "bb"] {
        let (machine, events) = boot(&fleet, agent).await;
        assert!(
            fake.file(&machine, STAGED_PACKED).is_some(),
            "uploaded to {machine}"
        );
        assert_eq!(
            fact(&events, crate::fleet::build_fetch::BUILD_SOURCE_FACT),
            Some("upload")
        );
    }
    assert_eq!(pushes(&fake), 1);
}

#[tokio::test]
async fn without_an_awake_runner_each_machine_gets_its_upload() {
    let (fleet, fake, fetches) = fleet_with(BuildSource::Cloud, WORKING);
    let (machine, events) = boot(&fleet, "aa").await;
    assert!(fake.file(&machine, STAGED_PACKED).is_some());
    assert!(fetches.lock().is_empty());
    assert!(events.iter().any(|event| matches!(
        event,
        BootEvent::Log { line, .. } if line.contains("no awake merge queue runner")
    )));
}

#[tokio::test]
async fn a_build_the_runner_already_holds_is_not_pushed_again() {
    let (fleet, fake, fetches) = fleet_with(BuildSource::Cloud, WORKING);
    runner(&fake);
    let index = CacheIndex {
        builds: vec![BuildRecord {
            build: digest(),
            commit: String::new(),
            sha256: sha256_hex(BUILD),
            size: BUILD.len() as u64,
            packed_size: 1,
            published_ms: 1,
            used_ms: 1,
            dir: String::new(),
            origin: crate::build_cache::BuildOrigin::Pushed,
            delta: None,
            toolchain: None,
            attestation: None,
        }],
        ..CacheIndex::default()
    };
    fake.put_file(
        RUNNER,
        &format!("{CACHE}/index.json"),
        serde_json::to_vec(&index).expect("json"),
    );
    let (machine, events) = boot(&fleet, "aa").await;
    assert_eq!(fake.file(&machine, STAGED_PACKED), None);
    assert_eq!(pushes(&fake), 0);
    assert_eq!(fetches.lock().len(), 1);
    assert_eq!(
        fact(&events, crate::fleet::build_fetch::BUILD_SOURCE_FACT),
        Some("runner cache (pushed)")
    );
}
