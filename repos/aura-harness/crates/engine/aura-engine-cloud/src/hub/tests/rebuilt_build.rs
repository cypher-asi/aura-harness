//! A new machine that would get the hub's aura build while the cloud
//! build rebuilds waits for the rebuild, so it gets the build once; a
//! runner checked meanwhile is never called up to date.

use super::*;
use crate::boot::{BootEvent, BootStage};
use crate::hub::node_update::REBUILD_WAIT;
use std::time::Duration;
use tokio::sync::mpsc::UnboundedReceiver;

/// The build of the snapshot new machines start from: not the hub's.
const SNAPSHOT_BUILD: &str = "0123456789abcdef";

/// A hub giving machines the build in a file holding `build`, and that
/// file.
fn hub_giving(build: &[u8]) -> (Arc<CloudHub>, tempfile::TempDir, PathBuf) {
    let dir = tempfile::tempdir().expect("tempdir");
    let binary = dir.path().join("aura-linux");
    std::fs::write(&binary, build).expect("write");
    let store: Arc<dyn Store> =
        Arc::new(RocksStore::open(dir.path().join("db"), false).expect("open"));
    let hub = CloudHub::new(
        CloudConfig::defaults(),
        store,
        dir.path().join("cloud"),
        Arc::new(FakeProvider::new()),
        AuraBinary::Upload(binary.clone()),
    )
    .expect("hub");
    (hub, dir, binary)
}

/// What `shown` has said on the snapshot stage so far: its waiting
/// lines, and its log lines.
fn snapshot_lines(shown: &mut UnboundedReceiver<BootEvent>) -> (Vec<String>, Vec<String>) {
    let (mut waits, mut logs) = (Vec::new(), Vec::new());
    while let Ok(event) = shown.try_recv() {
        match event {
            BootEvent::Waiting {
                stage: BootStage::Snapshot,
                what: Some(what),
                ..
            } => waits.push(what),
            BootEvent::Log {
                stage: BootStage::Snapshot,
                line,
                ..
            } => logs.push(line),
            _ => {}
        }
    }
    (waits, logs)
}

#[tokio::test]
async fn a_new_machine_waits_for_the_rebuild_and_gets_the_rebuilt_build() {
    let (hub, _dir, binary) = hub_giving(b"old build");
    hub.snapshots.pretend_rebuilding(true);
    let (boot, mut shown) = BootReporter::channel();
    let start = {
        let hub = Arc::clone(&hub);
        tokio::spawn(async move {
            hub.await_rebuilt_build(Some(SNAPSHOT_BUILD), &boot).await;
            hub.build_to_install(Some(SNAPSHOT_BUILD)).await
        })
    };
    let (what, limit) = loop {
        if let BootEvent::Waiting {
            stage: BootStage::Snapshot,
            what: Some(what),
            limit,
        } = shown.recv().await.expect("the start says what it waits on")
        {
            break (what, limit);
        }
    };
    assert!(
        what.contains("cloud binary to finish rebuilding") && what.contains("aura-linux.build.log"),
        "{what}"
    );
    assert_eq!(limit, Some(REBUILD_WAIT));
    assert!(!start.is_finished(), "it waits for the rebuild");

    std::fs::write(&binary, b"the rebuilt build").expect("write");
    hub.snapshots.pretend_rebuilding(false);
    let installed = start.await.expect("joined");
    assert_eq!(installed.as_deref(), Some(&b"the rebuilt build"[..]));
}

#[tokio::test]
async fn a_new_machine_waits_only_when_it_would_get_a_build_being_replaced() {
    let (hub, _dir, _binary) = hub_giving(b"old build");
    let (boot, mut shown) = BootReporter::channel();
    tokio::time::timeout(
        Duration::from_secs(5),
        hub.await_rebuilt_build(Some(SNAPSHOT_BUILD), &boot),
    )
    .await
    .expect("no rebuild runs, so no wait");
    assert_eq!(
        hub.build_to_install(Some(SNAPSHOT_BUILD)).await.as_deref(),
        Some(&b"old build"[..])
    );

    let current = hub.hub_build().await.expect("the hub's build");
    hub.snapshots.pretend_rebuilding(true);
    tokio::time::timeout(
        Duration::from_secs(5),
        hub.await_rebuilt_build(Some(&current), &boot),
    )
    .await
    .expect("its snapshot has the hub's build: nothing to install, so no wait");
    let (waits, _) = snapshot_lines(&mut shown);
    assert!(waits.is_empty(), "{waits:?}");
}

/// After an app restart at 17:16 on 2026-12-08, runners on the build the
/// hub was replacing were called up to date before it adopted the new
/// one, and an idle one kept the old build.
#[tokio::test]
async fn a_runner_checked_before_the_hub_knows_its_build_is_not_up_to_date() {
    use crate::hub::queue_runner::{BuildNow, HubBuild};
    let (hub, _dir, binary) = hub_giving(b"old build");
    let old = hub.hub_build().await.expect("the hub's build");
    hub.snapshots.pretend_rebuilding(true);
    assert_eq!(hub.hub_build_now().await, HubBuild::Unknown);
    let linked_old = HubBuild::Known(old.clone());
    for linked in [&HubBuild::Unknown, &linked_old] {
        assert_eq!(
            hub.runner_outdated_now(Some(&old), linked).await,
            BuildNow::Unknown,
            "never up to date against the build being replaced"
        );
    }

    std::fs::write(&binary, b"the rebuilt build").expect("write");
    hub.snapshots.pretend_rebuilding(false);
    let new = hub.hub_build().await.expect("the rebuilt build");
    assert_eq!(hub.hub_build_now().await, HubBuild::Known(new.clone()));
    assert_eq!(
        hub.runner_outdated_now(Some(&old), &HubBuild::Unknown)
            .await,
        BuildNow::Changed(Some(new.clone())),
        "linked while unknown, on the old build: outdated once known"
    );
    assert_eq!(
        hub.runner_outdated_now(Some(&new), &HubBuild::Unknown)
            .await,
        BuildNow::Changed(None),
        "on the new build: up to date"
    );
    assert_eq!(
        hub.runner_outdated_now(Some(&old), &HubBuild::Known(new))
            .await,
        BuildNow::AsLinked
    );
}

#[tokio::test(start_paused = true)]
async fn a_new_machine_stops_waiting_for_a_long_rebuild_and_gets_the_build_there_is() {
    let (hub, _dir, _binary) = hub_giving(b"old build");
    let current = hub.hub_build().await.expect("the hub's build");
    hub.snapshots.pretend_rebuilding(true);
    let (boot, mut shown) = BootReporter::channel();
    let began = tokio::time::Instant::now();
    hub.await_rebuilt_build(Some(SNAPSHOT_BUILD), &boot).await;
    assert!(began.elapsed() >= REBUILD_WAIT, "{:?}", began.elapsed());
    let (_, logs) = snapshot_lines(&mut shown);
    assert!(
        logs.iter()
            .any(|line| line.contains("still rebuilding") && line.contains(&current)),
        "{logs:?}"
    );
    assert_eq!(
        hub.build_to_install(Some(SNAPSHOT_BUILD)).await.as_deref(),
        Some(&b"old build"[..])
    );
}
