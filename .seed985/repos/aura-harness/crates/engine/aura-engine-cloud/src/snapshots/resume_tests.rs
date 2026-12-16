//! A project build a closed hub left mid-way is resumed on its builder by
//! the next hub: its workspace moves to the build commit, keeping what it
//! had compiled.

use std::collections::BTreeMap;
use std::sync::Arc;

use super::tests::{builder, project};
use super::{SnapshotRecord, BUILDER_TTL_SECS};
use crate::fake::FakeProvider;
use crate::names::{BASE_SNAPSHOT, LABEL_INSTALL, LABEL_PROJECT, LABEL_ROLE, ROLE_BUILDER};
use crate::provider::{MachineInfo, MachineOrigin, MachineStatus, NewMachine, VmProvider};
use crate::ExecOutput;
use aura_config::MachineSize;
use aura_core_types::{VmEvent, VmSource};

const LEFT: &str = "aura-proj-p1-build-0ld000";

/// A builder of `project`'s snapshot made from the base, as a hub that
/// closed mid-build leaves it.
async fn left_by_a_closed_hub(fake: &FakeProvider, project: &str) {
    let labels = BTreeMap::from([
        (LABEL_INSTALL.to_string(), "inst-1".to_string()),
        (LABEL_ROLE.to_string(), ROLE_BUILDER.to_string()),
        (LABEL_PROJECT.to_string(), project.to_string()),
    ]);
    let spec = NewMachine {
        name: LEFT.to_string(),
        size: MachineSize::S4x16,
        isolated: true,
        shared: false,
        labels,
        env: BTreeMap::new(),
        packages: Vec::new(),
        networks: Vec::new(),
        delete_after_secs: Some(BUILDER_TTL_SECS),
        secrets: Vec::new(),
    };
    fake.create(&spec, &MachineOrigin::Snapshot(BASE_SNAPSHOT.to_string()))
        .await
        .expect("left");
}

#[tokio::test]
async fn a_build_a_closed_hub_left_is_resumed_on_its_builder() {
    let dir = project();
    let home = tempfile::tempdir().expect("home");
    let fake = FakeProvider::new();
    let (closed, _) = builder(&fake, home.path());
    closed.ensure_base().await.expect("base");
    left_by_a_closed_hub(&fake, "p1").await;
    fake.set_status(LEFT, MachineStatus::Hibernated);

    let (hub, ledger) = builder(&fake, home.path());
    let record = hub
        .ensure_project("p1", dir.path(), None, false)
        .await
        .expect("resumed");
    let creates = fake.calls_matching("Create(");
    assert_eq!(creates.len(), 2, "the base's and the one left: {creates:?}");
    let calls = fake.calls();
    for call in [
        format!("SetDeleteAfter({LEFT}, {BUILDER_TTL_SECS})"),
        format!("Wake({LEFT})"),
        format!("SaveSnapshot({LEFT}, aura-proj-p1)"),
        format!("Destroy({LEFT})"),
    ] {
        assert!(calls.contains(&call), "{call} missing: {calls:?}");
    }
    assert!(
        calls
            .iter()
            .any(|c| c.starts_with(&format!("Exec({LEFT}, ")) && c.contains("git bundle unbundle")),
        "its workspace moves to the commit: {calls:?}"
    );
    assert!(
        !calls.iter().any(|c| c.contains("git clone")),
        "nothing is cloned again: {calls:?}"
    );
    assert_eq!((record.version, record.warm), (1, 0));
    assert_eq!(
        ledger.events("0://cloud/project/p1"),
        vec![VmEvent::SnapshotSaved]
    );
}

#[tokio::test]
async fn a_builder_left_on_an_older_base_is_not_resumed() {
    let dir = project();
    let home = tempfile::tempdir().expect("home");
    let fake = FakeProvider::new();
    let (closed, _) = builder(&fake, home.path());
    let base = closed.ensure_base().await.expect("base");
    left_by_a_closed_hub(&fake, "p1").await;
    let rebuilt = SnapshotRecord {
        version: base.version + 1,
        ..base
    };
    closed
        .store(BASE_SNAPSHOT, rebuilt)
        .await
        .expect("base rebuilt");

    let (hub, _) = builder(&fake, home.path());
    hub.ensure_project("p1", dir.path(), None, false)
        .await
        .expect("built");
    let creates = fake.calls_matching("Create(");
    assert_eq!(creates.len(), 3, "a new builder: {creates:?}");
    let touched: Vec<_> = fake
        .calls()
        .into_iter()
        .filter(|c| c.contains(LEFT) && !c.starts_with("Create("))
        .collect();
    assert!(touched.is_empty(), "left to its delete-after: {touched:?}");
    assert!(fake.machine(LEFT).is_some());
}

#[tokio::test]
async fn a_resumed_build_that_fails_is_made_on_a_new_builder() {
    let dir = project();
    let home = tempfile::tempdir().expect("home");
    let fake = FakeProvider::new();
    let (closed, _) = builder(&fake, home.path());
    closed.ensure_base().await.expect("base");
    left_by_a_closed_hub(&fake, "p1").await;
    fake.on_exec(Arc::new(|machine, command, _| {
        let failed = machine == LEFT && command.contains("git bundle unbundle");
        ExecOutput {
            exit_code: i32::from(failed),
            stdout: Vec::new(),
            stderr: if failed {
                b"fatal: not a git repository".to_vec()
            } else {
                Vec::new()
            },
        }
    }));

    let (hub, ledger) = builder(&fake, home.path());
    hub.ensure_project("p1", dir.path(), None, false)
        .await
        .expect("built on a new builder");
    assert!(fake.machine(LEFT).is_none(), "the one left is destroyed");
    let creates = fake.calls_matching("Create(");
    assert_eq!(creates.len(), 3, "{creates:?}");
    assert!(
        creates[2].contains("Snapshot(\"aura-base\")"),
        "{}",
        creates[2]
    );
    assert!(fake.calls().iter().any(|c| c.contains("git clone")));
    assert_eq!(
        ledger.events("0://cloud/project/p1"),
        vec![VmEvent::Error, VmEvent::SnapshotSaved]
    );
}

#[tokio::test]
async fn a_builder_left_behind_is_resumed_by_one_build_at_a_time() {
    let home = tempfile::tempdir().expect("home");
    let fake = FakeProvider::new();
    let (hub, _) = builder(&fake, home.path());
    let base = hub.ensure_base().await.expect("base");
    left_by_a_closed_hub(&fake, "p1").await;

    let first = hub.left_behind("p1", &base).await.expect("found");
    assert_eq!(first.machine.name, LEFT);
    assert!(
        hub.left_behind("p1", &base).await.is_none(),
        "a build is on it"
    );
    drop(first);
    assert!(hub.left_behind("p1", &base).await.is_some());
    assert!(
        hub.left_behind("p2", &base).await.is_none(),
        "another project's"
    );
}

#[tokio::test]
async fn without_its_version_a_builder_counts_as_made_from_the_base_it_postdates() {
    let home = tempfile::tempdir().expect("home");
    let fake = FakeProvider::new();
    let (hub, _) = builder(&fake, home.path());
    let base = hub.ensure_base().await.expect("base");
    left_by_a_closed_hub(&fake, "p1").await;
    let mut left = fake.machine(LEFT).expect("left");
    left.source = Some(VmSource::Snapshot {
        name: BASE_SNAPSHOT.to_string(),
        version: None,
    });
    for (created_ms, resumed) in [(base.built_ms + 1, true), (base.built_ms - 1, false)] {
        fake.insert_machine(MachineInfo {
            created_ms,
            ..left.clone()
        });
        let found = hub.left_behind("p1", &base).await;
        assert_eq!(found.is_some(), resumed, "created at {created_ms}");
    }
}
