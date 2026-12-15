//! A merge queue runner whose new build failed its probation is put back
//! on the build its machine kept from before, and the hub never installs
//! the rejected build on a runner again: not when it recycles one either.

use super::*;
use crate::fleet::{build_digest, RESTORE_PREVIOUS, ROLL_BACK_BINARY};
use crate::provider::{MachineOrigin, NewMachine, VmProvider};
use crate::snapshots::{START_NODE, STOP_NODE};

/// The snapshot build a recycled runner's machine says it runs.
const SNAPSHOT_BUILD: &str = "0123456789abcdef";

/// A hub giving machines the build `build`, with a runner machine
/// `runner` that answers every command with `exit_code` and `stderr`.
fn hub_giving(
    build: &[u8],
    exit_code: i32,
    stderr: &'static [u8],
) -> (Arc<CloudHub>, FakeProvider, tempfile::TempDir) {
    let dir = tempfile::tempdir().expect("tempdir");
    let binary = dir.path().join("aura-linux");
    std::fs::write(&binary, build).expect("write");
    let store: Arc<dyn Store> =
        Arc::new(RocksStore::open(dir.path().join("db"), false).expect("open"));
    let fake = FakeProvider::new();
    fake.on_exec(Arc::new(move |_, _, _| crate::ExecOutput {
        exit_code,
        stdout: Vec::new(),
        stderr: stderr.to_vec(),
    }));
    let hub = CloudHub::new(
        CloudConfig::defaults(),
        store,
        dir.path().join("cloud"),
        Arc::new(fake.clone()),
        AuraBinary::Upload(binary),
    )
    .expect("hub");
    (hub, fake, dir)
}

/// The runner's machine on `fake`.
async fn runner(fake: &FakeProvider) -> String {
    fake.create(&NewMachine::named("runner"), &MachineOrigin::Fresh)
        .await
        .expect("runner")
        .name
}

#[tokio::test]
async fn a_rejected_runner_build_is_put_back_and_its_node_restarted_on_the_one_before() {
    let (hub, fake, _dir) = hub_giving(b"new build", 0, b"");
    let machine = runner(&fake).await;

    hub.roll_back_queue_runner(&machine, "b545e3d310b7")
        .await
        .expect("put back");

    let script = format!("{ROLL_BACK_BINARY}; {STOP_NODE}; {RESTORE_PREVIOUS}; {START_NODE}");
    assert_eq!(
        fake.calls_matching(&format!("Exec({machine}, {script})"))
            .len(),
        1
    );
}

#[tokio::test]
async fn a_runner_with_no_build_before_keeps_its_own_and_says_why() {
    let (hub, fake, _dir) = hub_giving(b"new build", 3, b"no build before is kept on this machine");
    let machine = runner(&fake).await;

    let error = hub
        .roll_back_queue_runner(&machine, "b545e3d310b7")
        .await
        .expect_err("nothing to put back");

    assert!(
        error.to_string().contains("no build before is kept"),
        "{error}"
    );
}

#[tokio::test]
async fn a_build_a_runner_rejected_is_not_installed_on_a_recycled_runner() {
    let (hub, fake, _dir) = hub_giving(b"new build", 1, b"no build before is kept on this machine");
    assert_eq!(
        hub.runner_build_to_install(Some(SNAPSHOT_BUILD))
            .await
            .as_deref(),
        Some(&b"new build"[..]),
        "nothing rejected yet"
    );

    let rejected = build_digest(b"new build");
    hub.roll_back_queue_runner(&runner(&fake).await, &rejected)
        .await
        .expect_err("nothing to put back");

    assert_eq!(
        hub.runner_build_to_install(Some(SNAPSHOT_BUILD)).await,
        None
    );
    assert_eq!(
        hub.build_to_install(Some(SNAPSHOT_BUILD)).await.as_deref(),
        Some(&b"new build"[..]),
        "agents' machines still get it"
    );
}

#[tokio::test]
async fn a_rebuilt_hub_build_is_installed_on_a_runner_again() {
    let (hub, _fake, dir) = hub_giving(b"new build", 0, b"");
    hub.reject_runner_build(&build_digest(b"new build"));

    std::fs::write(dir.path().join("aura-linux"), b"a rebuilt build").expect("rebuild");

    assert_eq!(
        hub.runner_build_to_install(Some(SNAPSHOT_BUILD))
            .await
            .as_deref(),
        Some(&b"a rebuilt build"[..])
    );
}
