//! A build on the project's last snapshot uploads only the commits that
//! snapshot lacks, or nothing when it has them all.

use std::path::Path;
use std::sync::Arc;

use parking_lot::Mutex;

use super::tests::{git, project};
use super::{AuraBinary, SnapshotBuilder, SnapshotSettings};
use crate::fake::FakeProvider;
use crate::fleet::MemoryLedger;
use crate::workspace::SNAPSHOT_BUNDLE;
use crate::ExecOutput;
use aura_config::MachineSize;

/// A builder of `fake` in `home`, light first or not.
fn builder(fake: &FakeProvider, home: &Path, light_first: bool) -> Arc<SnapshotBuilder> {
    Arc::new(SnapshotBuilder::new(
        Arc::new(fake.clone()),
        Arc::new(MemoryLedger::default()),
        SnapshotSettings {
            install: "inst-1".to_string(),
            size: MachineSize::S4x16,
            isolated: true,
            aura_version: "0.1.0".to_string(),
            binary: AuraBinary::Installed,
            request_builds: false,
            light_first,
        },
        home.join("cloud"),
    ))
}

/// A project whose `main` is on a local `origin`; returns it and origin.
fn project_with_origin() -> (tempfile::TempDir, tempfile::TempDir) {
    let origin = tempfile::tempdir().expect("origin");
    git(origin.path(), &["init", "-q", "--bare"]);
    git(origin.path(), &["symbolic-ref", "HEAD", "refs/heads/main"]);
    let hub = project();
    let url = origin.path().to_string_lossy().to_string();
    git(hub.path(), &["remote", "add", "origin", &url]);
    git(
        hub.path(),
        &["push", "-q", "origin", "HEAD:refs/heads/main"],
    );
    (hub, origin)
}

/// The bundle each workspace script found on its builder, `None` for a
/// script that found none.
type Seen = Arc<Mutex<Vec<Option<Vec<u8>>>>>;

/// A fake that keeps what [`Seen`] holds.
fn recording() -> (FakeProvider, Seen) {
    let fake = FakeProvider::new();
    let seen = Arc::new(Mutex::new(Vec::new()));
    let (handle, kept) = (fake.clone(), Arc::clone(&seen));
    fake.on_exec(Arc::new(move |machine, command, _| {
        if command.contains("refs/aura/hub-head") {
            kept.lock().push(handle.file(machine, SNAPSHOT_BUNDLE));
        }
        ExecOutput::default()
    }));
    (fake, seen)
}

#[tokio::test]
async fn a_warm_build_uploads_only_the_commits_since_the_last_snapshot() {
    let (hub, _origin) = project_with_origin();
    let home = tempfile::tempdir().expect("home");
    let (fake, seen) = recording();
    let builder = builder(&fake, home.path(), false);
    let first = builder
        .ensure_project("p1", hub.path(), None, false)
        .await
        .expect("build");
    let since = first.commit.clone().expect("commit");

    std::fs::write(hub.path().join("Cargo.lock"), "v2").expect("write");
    git(hub.path(), &["commit", "-qam", "v2"]);
    git(
        hub.path(),
        &["push", "-q", "origin", "HEAD:refs/heads/main"],
    );
    builder
        .ensure_project("p1", hub.path(), None, false)
        .await
        .expect("start");
    builder.rebuilt("p1").await;

    let seen = seen.lock().clone();
    assert_eq!(seen.len(), 2, "the first build and the warm one");
    let full = seen[0].as_ref().expect("the whole history");
    let thin = seen[1].as_ref().expect("the new commits");
    assert!(
        !String::from_utf8_lossy(full).contains(&format!("\n-{since}")),
        "the first build needs nothing"
    );
    assert!(
        String::from_utf8_lossy(thin).contains(&format!("\n-{since}")),
        "the warm build's bundle needs the last snapshot's commit"
    );
    let next = builder
        .ensure_project("p1", hub.path(), None, false)
        .await
        .expect("cached");
    assert_eq!(next.warm, 1);
}

#[tokio::test]
async fn a_full_build_on_a_light_snapshot_uploads_nothing() {
    let (hub, _origin) = project_with_origin();
    let home = tempfile::tempdir().expect("home");
    let (fake, seen) = recording();
    let builder = builder(&fake, home.path(), true);
    let light = builder
        .ensure_project("p1", hub.path(), None, false)
        .await
        .expect("light");
    assert!(light.light);
    builder.rebuilt("p1").await;

    let seen = seen.lock();
    assert_eq!(seen.len(), 2, "the light build and the full one");
    assert!(seen[0].is_some(), "the light build gets the history");
    assert!(seen[1].is_none(), "the full build needs no bundle");
    let uploads = fake
        .calls_matching("Upload(")
        .into_iter()
        .filter(|call| call.contains(SNAPSHOT_BUNDLE))
        .count();
    assert_eq!(uploads, 1);
}
