//! Only files survive between the sealing node and the recovery process.
use super::*;
use crate::MachineInfo;
use std::fs;

const ROOT: &str = "AURA_TEST_ARCHIVE_COPY_ROOT";
const DIRTY: &[u8] = b"uncommitted\0\xff\n";

#[tokio::test]
async fn a_reused_slot_cannot_reactivate_a_saved_placement() {
    let (saved, provider, dir) = hub();
    let agent = AgentId::new([1; 32]);
    let hex = agent.to_hex();
    let mut original = local_machine("aura-test", "https://aura-test.invalid");
    test_support::bind_managed_slot(&saved, agent, &mut original);
    adopt_machine_info(
        &saved,
        &provider,
        (agent, dir.path(), None),
        original.clone(),
    )
    .await;
    saved.save_placements();
    let mut recycled = original.clone();
    recycled
        .labels
        .insert("aura.generation".into(), "b".repeat(64));
    let fake = FakeProvider::new();
    let hub =
        test_support::managed_work_hub(dir.path(), Arc::clone(&saved.store), fake.clone()).unwrap();
    let boot = BootReporter::none();
    fake.insert_machine(recycled);
    assert!(hub.verify_saved_placement(agent, &boot).await.is_err());
    assert!(hub.is_placed(agent));
    assert!(hub.placement_identity(agent).is_none());
    assert!(!hub.fleet.has(&hex));
    assert!(hub.directory.holder(&hex).is_none());
    fake.insert_machine(original);
    hub.verify_saved_placement(agent, &boot).await.unwrap();
    assert_eq!(
        hub.placement_identity(agent),
        saved.placement_identity(agent)
    );
    let attempt = hub.reserve_archive(agent, 1, 0, false).unwrap().unwrap();
    hub.mark_verified(&attempt, || Ok(())).unwrap();
    assert!(hub.archive_sealed(agent));
    assert!(hub.verify_saved_placement(agent, &boot).await.is_err());
    assert!(hub.placement_identity(agent).is_none());
    assert!(fake.calls_matching("Destroy(").is_empty());
    assert!(fake.calls_matching("CancelGeneration(").is_empty());
}

#[tokio::test]
async fn archive_copy_survives_process_restart() {
    if let Some(root) = std::env::var_os(ROOT) {
        return copy_without_ack(Path::new(&root)).await;
    }
    let root = tempfile::tempdir().unwrap();
    run_copy_process(root.path()).await;
    let (home, machine, tip): (PathBuf, MachineInfo, String) =
        serde_json::from_slice(&fs::read(root.path().join("source.json")).unwrap()).unwrap();
    assert_copy(&home, &tip);
    let store = Arc::new(RocksStore::open(home.join("db"), false).unwrap());
    reject_uncertain_sources(&home, &machine, &store).await;
    let fake = FakeProvider::new();
    let hub = test_support::managed_work_hub(&home, store, fake.clone()).unwrap();
    let agent = AgentId::new([1; 32]);
    fake.insert_machine(machine.clone());
    let mut retry = hub
        .reserve_archive(agent, 1, u64::MAX, false)
        .unwrap()
        .unwrap();
    let mut expected = placements(&home);
    assert!(retry.verified);
    hub.pin_archive(&mut retry).await.unwrap();
    hub.recall_archive(&retry, || true, &BootReporter::none())
        .await
        .unwrap();
    assert!(!hub.is_placed(agent));
    assert!(hub
        .recall_archive(&retry, || true, &BootReporter::none())
        .await
        .is_err());
    assert!(hub
        .reserve_archive(agent, 1, u64::MAX, false)
        .unwrap()
        .is_none());
    assert!(fake.machine(&machine.name).is_none());
    assert_eq!(fake.calls_matching("CancelGeneration("), [cancel(&machine)]);
    assert!(fake.calls_matching("Destroy(").is_empty());
    assert_copy(&home, &tip);
    let hex = agent.to_hex();
    expected.agents.remove(&hex).unwrap();
    expected.archives.remove(&hex).unwrap();
    expected.allocations.remove(&hex).unwrap();
    assert_eq!(placements(&home), expected);
}

fn placements(home: &Path) -> PlacementFile {
    serde_json::from_slice(&fs::read(home.join("cloud/placements.json")).unwrap()).unwrap()
}

fn cancel(machine: &MachineInfo) -> String {
    format!(
        "CancelGeneration({}, {})",
        machine.name, machine.labels["aura.generation"]
    )
}

fn assert_copy(home: &Path, tip: &str) {
    let project = home.join("project");
    assert_eq!(test_git(&project, &["rev-parse", SECOND]), tip);
    assert_eq!(fs::read(project.join("dirty.bin")).unwrap(), DIRTY);
}

fn dirty_work(at: &Managed) -> String {
    test_git(&at.machine, &["checkout", "-qb", SECOND]);
    let tip = test_commit(&at.machine, "draft", "only on VM");
    test_git(&at.machine, &["checkout", "-q", PIN]);
    fs::write(at.machine.join("dirty.bin"), DIRTY).unwrap();
    tip
}

async fn copy_without_ack(root: &Path) {
    let at = managed_in(Node::Current, tempfile::tempdir_in(root).unwrap()).await;
    let tip = dirty_work(&at);
    let machine = at.hub.fleet.view(&at.agent.to_hex()).unwrap().machine;
    at.fake.refuse("CancelGeneration");
    let mut first = at
        .hub
        .reserve_archive(at.agent, 1, 0, false)
        .unwrap()
        .unwrap();
    assert!(!first.verified);
    at.hub.pin_archive(&mut first).await.unwrap();
    at.hub
        .recall_archive(&first, || true, &BootReporter::none())
        .await
        .unwrap_err();
    assert_eq!(
        at.fake.calls_matching("CancelGeneration("),
        [cancel(&machine)]
    );
    assert!(at.fake.calls_matching("Destroy(").is_empty());
    assert!(at.fake.machine(&machine.name).is_some());
    assert!(at.hub.is_placed(at.agent));
    assert_eq!(at.asked.lock().len(), 1);
    assert_copy(at.dir.path(), &tip);
    // The parent owns the outer TempDir and removes both repositories.
    fs::write(
        root.join("source.json"),
        serde_json::to_vec(&(at.dir.keep(), machine, tip)).unwrap(),
    )
    .unwrap();
}

async fn reject_uncertain_sources(home: &Path, original: &MachineInfo, store: &Arc<RocksStore>) {
    let mut renamed = original.clone();
    renamed.name.push_str("-other");
    let mut missing = original.clone();
    missing.labels.remove(names::LABEL_OWNER);
    let mut foreign = original.clone();
    foreign
        .labels
        .insert(names::LABEL_OWNER.into(), "ffffffff".into());
    let mut replacement = original.clone();
    replacement
        .labels
        .insert("aura.generation".into(), "b".repeat(64));
    for inventory in [
        vec![],
        vec![&missing],
        vec![&renamed],
        vec![&foreign],
        vec![&replacement],
        vec![original, &renamed],
    ] {
        let agent = AgentId::new([1; 32]);
        let fake = FakeProvider::new();
        let hub = test_support::managed_work_hub(home, store.clone(), fake.clone()).unwrap();
        for machine in &inventory {
            fake.insert_machine((*machine).clone());
        }
        let retry = hub
            .reserve_archive(agent, 1, u64::MAX, false)
            .unwrap()
            .unwrap();
        assert!(retry.verified);
        assert!(hub
            .recall_archive(&retry, || true, &BootReporter::none())
            .await
            .is_err());
        assert!(fake.calls_matching("CancelGeneration(").is_empty());
        assert!(fake.calls_matching("Destroy(").is_empty());
        assert!(inventory.iter().all(|m| fake.machine(&m.name).is_some()));
        assert!(hub.is_placed(agent));
        assert_eq!(placements(home).archives[&agent.to_hex()], retry);
    }
}

#[tokio::test]
async fn archive_failed_verified_write_releases_seal_without_cancellation() {
    let at = managed(Node::Current).await;
    let tip = dirty_work(&at);
    let mut first = at
        .hub
        .reserve_archive(at.agent, 1, 0, false)
        .unwrap()
        .unwrap();
    at.hub.pin_archive(&mut first).await.unwrap();
    let saved = placements(at.dir.path());
    // Block only the atomic placement write, after the reservation has committed.
    fs::create_dir(at.dir.path().join("cloud/placements.json.tmp")).unwrap();
    let err = at
        .hub
        .recall_archive(&first, || true, &BootReporter::none())
        .await
        .unwrap_err();
    assert!(err.to_string().contains("save placements"), "{err}");
    assert_copy(at.dir.path(), &tip);
    assert_eq!(placements(at.dir.path()), saved);
    assert!(at.hub.is_placed(at.agent));
    assert!(at.fake.calls_matching("CancelGeneration(").is_empty());
    assert!(at.fake.calls_matching("Destroy(").is_empty());
    assert_eq!(
        *at.asked.lock(),
        [
            format!("seal {}", first.seal),
            format!("release {}", first.seal)
        ]
    );
}

async fn run_copy_process(root: &Path) {
    let mut child = tokio::process::Command::new(std::env::current_exe().unwrap());
    let test =
        "hub::tests::managed_checkpoint::archive_restart::archive_copy_survives_process_restart";
    child
        .args(["--exact", test, "--nocapture"])
        .env(ROOT, root)
        .kill_on_drop(true);
    assert!(tokio::time::timeout(LIMIT, child.status())
        .await
        .unwrap()
        .unwrap()
        .success());
}
