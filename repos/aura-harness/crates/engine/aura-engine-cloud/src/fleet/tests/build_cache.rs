//! A new machine fetches the hub's build from the merge queue runner's
//! build cache when the hub adopted it from there, and gets today's
//! upload whenever the cache can't give it: the boot never fails, nor
//! runs another build, because of the cache.

use super::*;
use crate::build_cache::{sha256_hex, sidecar_path, CachedBuild};
use crate::fleet::build_upload::{unpack, STAGED_PACKED};
use crate::provider::MachineInfo;

const BUILD: &[u8] = b"the hub's aura";
const RUNNER: &str = "aura-queue-r1";
const CAPABILITY: &str = "0f0f0f0f0f0f0f0f0f0f0f0f0f0f0f0f0f0f0f0f0f0f0f0f0f0f0f0f0f0f0f0f";
const INSTALLS: &str = "install -m 0755 /tmp/aura.update";

/// The runner machine holding the cache, in `status`.
fn runner(fake: &FakeProvider, status: MachineStatus) {
    fake.insert_machine(MachineInfo {
        id: "vm-q".into(),
        name: RUNNER.into(),
        status,
        region: String::new(),
        vcpu: 8,
        memory_bytes: 0,
        disk_bytes: 0,
        domain: format!("{RUNNER}.boxd.sh"),
        public_ip: String::new(),
        ssh_port: 0,
        isolated: false,
        shared: false,
        labels: std::collections::BTreeMap::new(),
        source: None,
        created_ms: 0,
        boot_ms: 0,
        last_connected_ms: 0,
    });
}

/// The sidecar of an adopted build `build` with sha256 `sha256`, given
/// to `fleet`; the folder it is in.
fn sidecar(fleet: &VmFleet, build: &[u8], sha256: &str) -> tempfile::TempDir {
    let dir = tempfile::tempdir().expect("tempdir");
    let path = sidecar_path(&dir.path().join("aura"));
    let cached = CachedBuild {
        build: crate::fleet::build_digest(build),
        commit: "c0ffee".into(),
        sha256: sha256.to_string(),
        runner: RUNNER.into(),
        capability: CAPABILITY.into(),
        source: None,
    };
    std::fs::write(&path, serde_json::to_vec(&cached).expect("json")).expect("write");
    fleet.set_build_sidecar(path);
    dir
}

/// Claims answered as a current node does, the fetch command with
/// `exit_code` and `stdout`, and everything else with success; the
/// fetch's stdin, when it ran.
fn answers(fake: &FakeProvider, exit_code: i32, stdout: &str) -> Arc<Mutex<Option<Vec<u8>>>> {
    let fetched = Arc::new(Mutex::new(None));
    let seen = Arc::clone(&fetched);
    let stdout = stdout.as_bytes().to_vec();
    fake.on_exec(Arc::new(move |machine, command, stdin| {
        if command == CLAIM_COMMAND {
            let claim: NodeClaim =
                serde_json::from_slice(stdin.unwrap_or_default()).expect("claim");
            assert_eq!(claim.node_id, machine);
            return claimed(&claim, NODE_PROTOCOL);
        }
        if command.contains("/v1/builds/") {
            *seen.lock() = Some(stdin.unwrap_or_default().to_vec());
            return crate::ExecOutput {
                exit_code,
                stdout: stdout.clone(),
                stderr: Vec::new(),
            };
        }
        crate::ExecOutput::default()
    }));
    fetched
}

/// Boot a machine that gets [`BUILD`]; what the boot showed.
async fn boot(fleet: &VmFleet, fake: &FakeProvider) -> (String, Vec<BootEvent>) {
    let mut ask = request("aa", MachineOrigin::Fresh);
    ask.update_to = Some(BUILD.to_vec());
    let (reporter, mut rx) = BootReporter::channel();
    let view = fleet
        .provision_reported(ask, &reporter)
        .await
        .expect("a boot never fails for the cache");
    assert_eq!(view.state, VmState::Ready);
    let calls = fake.calls();
    let at = |needle: &str| {
        calls
            .iter()
            .position(|call| call.contains(needle))
            .unwrap_or_else(|| panic!("{needle} not called: {calls:?}"))
    };
    assert!(at(INSTALLS) < at(CLAIM_COMMAND), "{calls:?}");
    (view.machine.name, drain(&mut rx))
}

fn logged(events: &[BootEvent], needle: &str) -> bool {
    events
        .iter()
        .any(|event| matches!(event, BootEvent::Log { line, .. } if line.contains(needle)))
}

#[tokio::test]
async fn a_cached_build_is_fetched_from_the_runner_and_not_uploaded() {
    let (fleet, fake, _) = fleet(Duration::from_secs(300));
    runner(&fake, MachineStatus::Running);
    let _sidecar = sidecar(&fleet, BUILD, &sha256_hex(BUILD));
    let fetched = answers(&fake, 0, "");
    let (machine, events) = boot(&fleet, &fake).await;
    assert_eq!(fake.file(&machine, STAGED_PACKED), None, "nothing uploaded");
    let stdin = fetched.lock().clone().expect("fetched");
    assert_eq!(
        String::from_utf8_lossy(&stdin),
        format!("Authorization: Bearer {CAPABILITY}\n")
    );
    let fetch = fake
        .calls()
        .into_iter()
        .find(|call| call.contains("/v1/builds/"))
        .expect("the fetch ran");
    assert!(
        !fetch.contains(CAPABILITY),
        "the bearer stays off the command"
    );
    assert!(
        fetch.contains(&sha256_hex(BUILD)),
        "checked against the hub's hash"
    );
    assert_eq!(fact(&events, BUILD_SOURCE_FACT), Some("runner cache"));
}

/// Boot with the cache as `setup` leaves it, and check the build was
/// uploaded; the boot's events and whether the fetch ran.
async fn uploads(
    setup: impl FnOnce(&VmFleet, &FakeProvider) -> Option<tempfile::TempDir>,
    fetch_exit: i32,
    fetch_stdout: &str,
) -> (Vec<BootEvent>, bool) {
    let (fleet, fake, _) = fleet(Duration::from_secs(300));
    let _kept = setup(&fleet, &fake);
    let fetched = answers(&fake, fetch_exit, fetch_stdout);
    let (machine, events) = boot(&fleet, &fake).await;
    let packed = fake
        .file(&machine, STAGED_PACKED)
        .expect("the build was uploaded");
    assert_eq!(unpack(&packed), BUILD);
    assert_eq!(fact(&events, BUILD_SOURCE_FACT), Some("upload"));
    let ran = fetched.lock().is_some();
    (events, ran)
}

#[tokio::test]
async fn a_build_the_runner_lacks_is_uploaded() {
    let (events, ran) = uploads(
        |fleet, fake| {
            runner(fake, MachineStatus::Running);
            Some(sidecar(fleet, BUILD, &sha256_hex(BUILD)))
        },
        3,
        "http 404",
    )
    .await;
    assert!(ran);
    assert!(logged(&events, "no cached build (HTTP 404)"));
}

#[tokio::test]
async fn a_fetched_build_whose_hash_is_not_the_hubs_is_uploaded() {
    let (events, ran) = uploads(
        |fleet, fake| {
            runner(fake, MachineStatus::Running);
            Some(sidecar(fleet, BUILD, &sha256_hex(BUILD)))
        },
        5,
        "",
    )
    .await;
    assert!(ran);
    assert!(logged(&events, "hash mismatch"));
}

#[tokio::test]
async fn a_failed_download_is_uploaded() {
    let (events, ran) = uploads(
        |fleet, fake| {
            runner(fake, MachineStatus::Running);
            Some(sidecar(fleet, BUILD, &sha256_hex(BUILD)))
        },
        3,
        "http 000",
    )
    .await;
    assert!(ran);
    assert!(logged(&events, "fetch failed"));
}

#[tokio::test]
async fn a_sleeping_runner_is_not_woken_and_the_build_is_uploaded() {
    let (events, ran) = uploads(
        |fleet, fake| {
            runner(fake, MachineStatus::Hibernated);
            Some(sidecar(fleet, BUILD, &sha256_hex(BUILD)))
        },
        0,
        "",
    )
    .await;
    assert!(!ran);
    assert!(logged(&events, "asleep"));
}

#[tokio::test]
async fn a_hub_build_made_here_is_uploaded() {
    let (events, ran) = uploads(
        |fleet, _| {
            let dir = tempfile::tempdir().expect("tempdir");
            fleet.set_build_sidecar(dir.path().join("aura.cache.json"));
            Some(dir)
        },
        0,
        "",
    )
    .await;
    assert!(!ran);
    assert!(logged(&events, "no cached build"));
    let (_, ran) = uploads(|_, _| None, 0, "").await;
    assert!(!ran, "no sidecar set at all");
}

#[tokio::test]
async fn a_sidecar_for_another_build_is_uploaded() {
    let (events, ran) = uploads(
        |fleet, fake| {
            runner(fake, MachineStatus::Running);
            Some(sidecar(
                fleet,
                b"an older aura",
                &sha256_hex(b"an older aura"),
            ))
        },
        0,
        "",
    )
    .await;
    assert!(!ran);
    assert!(logged(&events, "no cached build of"));
}

#[tokio::test]
async fn a_cached_build_whose_hash_differs_from_the_hubs_is_not_fetched() {
    let (events, ran) = uploads(
        |fleet, fake| {
            runner(fake, MachineStatus::Running);
            Some(sidecar(fleet, BUILD, &"f".repeat(64)))
        },
        0,
        "",
    )
    .await;
    assert!(!ran);
    assert!(logged(&events, "hash mismatch"));
}

#[tokio::test]
async fn the_cloud_hub_is_named_the_adopted_build_members_fetch() {
    let (fleet, _fake, _) = fleet(Duration::from_secs(300));
    let _sidecar = sidecar(&fleet, BUILD, &sha256_hex(BUILD));
    let digest = crate::fleet::build_digest(BUILD);
    let source = fleet.build_source((BUILD, &digest)).await.expect("adopted");
    assert_eq!(source.build, digest);
    assert_eq!(source.sha256, sha256_hex(BUILD));
    assert_eq!(source.runner, RUNNER);
    assert_eq!(source.capability, CAPABILITY);
}

#[tokio::test]
async fn hub_activation_requires_both_the_adopted_id_and_hash() {
    let (fleet, fake, _) = fleet(Duration::from_secs(300));
    let digest = crate::fleet::build_digest(BUILD);
    for (bytes, hash) in [
        (b"another build".as_slice(), sha256_hex(BUILD)),
        (BUILD, sha256_hex(b"another build")),
    ] {
        let _sidecar = sidecar(&fleet, bytes, &hash);
        let why = fleet
            .build_source((BUILD, &digest))
            .await
            .expect_err("mismatched adoption record");
        assert!(why.contains("no matching adopted cloud build"), "{why}");
    }
    assert!(fake.calls().is_empty());
}
