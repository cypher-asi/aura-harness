//! Starts can use a compatible build during refresh without declaring
//! a runner up to date against a build being replaced.

use super::*;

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

#[tokio::test(start_paused = true)]
async fn startup_selects_now_and_the_next_update_sees_the_replacement() {
    let (hub, _dir, binary) = hub_giving(b"old build");
    let old = hub.hub_build().await.expect("current digest");
    hub.snapshots.pretend_rebuilding(true);
    std::fs::write(binary.with_extension("build.log"), "previous attempt").expect("log");
    assert_eq!(hub.cloud_binary_rebuild_log(), None);
    let began = tokio::time::Instant::now();
    assert_eq!(
        hub.build_to_install(Some("snapshot")).await.as_deref(),
        Some(&b"old build"[..])
    );
    assert_eq!(hub.build_to_install(Some(&old)).await, None);
    assert_eq!(began.elapsed(), std::time::Duration::ZERO);
    assert!(hub.snapshots.binary_refreshing());

    std::fs::write(binary, b"replacement").expect("refresh");
    hub.snapshots.pretend_rebuilding(false);
    assert_eq!(
        hub.build_to_install(Some(&old)).await.as_deref(),
        Some(&b"replacement"[..])
    );
}

#[tokio::test]
async fn unavailable_or_incompatible_uploads_are_not_selected_during_refresh() {
    let (hub, _dir, binary) = hub_giving(b"\x7fELF\0libc.so.6\0GLIBC_2.99\0");
    hub.snapshots.pretend_rebuilding(true);
    assert_eq!(hub.build_to_install(None).await, None);
    std::fs::write(&binary, b"").expect("empty");
    assert_eq!(hub.build_to_install(None).await, None);
    std::fs::remove_file(binary).expect("remove");
    assert_eq!(hub.build_to_install(None).await, None);
    assert!(
        hub.snapshots.ensure_base().await.is_err(),
        "a fresh base needs the file"
    );
}

#[cfg(unix)]
#[tokio::test]
async fn startup_checks_the_existing_protocol_even_during_refresh() {
    use std::os::unix::fs::PermissionsExt;
    let (hub, _dir, binary) = hub_giving(b"#!/bin/sh\necho 0\n");
    std::fs::set_permissions(&binary, std::fs::Permissions::from_mode(0o700)).expect("executable");
    hub.snapshots.pretend_rebuilding(true);
    assert_eq!(hub.build_to_install(None).await, None);
    let current = format!(
        "#!/bin/sh\necho {}\n# compatible\n",
        aura_core_protocol::cloud::NODE_PROTOCOL
    );
    std::fs::write(binary, &current).expect("write");
    assert_eq!(hub.build_to_install(None).await, Some(current.into_bytes()));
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
