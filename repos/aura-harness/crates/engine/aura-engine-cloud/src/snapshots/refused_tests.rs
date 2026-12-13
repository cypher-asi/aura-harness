//! A cloud build a base build refused is refused at once afterwards,
//! without a builder, until the file changes; one that says here it is
//! older than the hub never gets a builder; and a refused build is
//! rebuilt when the hub has the script.

use std::path::Path;
use std::sync::atomic::{AtomicU32, Ordering};
use std::sync::Arc;
use std::time::Duration;

use super::tests::{builder_with, fake_binary, printed, speaking};
use super::*;
use crate::error::CloudError;
use crate::fake::FakeProvider;
use crate::fleet::MemoryLedger;
use aura_core_protocol::cloud::NODE_PROTOCOL;

/// A script at `path` answering `node protocol` with `protocol`, written
/// by a shell so no file this process holds open for writing makes the
/// exec fail as busy.
fn speaking_stub(path: &Path, protocol: u32) {
    let wrote = std::process::Command::new("sh")
        .args([
            "-c",
            "printf '#!/bin/sh\\necho %s\\n' \"$1\" > \"$2\" && chmod 755 \"$2\"",
            "sh",
            &protocol.to_string(),
        ])
        .arg(path)
        .status()
        .expect("sh");
    assert!(wrote.success());
}

/// A fake whose builders answer [`CHECK_PROTOCOL`] with what `protocol`
/// holds at the time.
fn speaking_as(protocol: &Arc<AtomicU32>) -> FakeProvider {
    let fake = FakeProvider::new();
    let protocol = Arc::clone(protocol);
    fake.on_exec(Arc::new(move |_, command, _| {
        if command == CHECK_PROTOCOL {
            printed(protocol.load(Ordering::SeqCst))
        } else {
            crate::ExecOutput::default()
        }
    }));
    fake
}

#[tokio::test]
async fn a_binary_that_says_here_it_is_older_never_gets_a_builder() {
    let home = tempfile::tempdir().expect("home");
    let binary = home.path().join("aura");
    speaking_stub(&binary, NODE_PROTOCOL - 1);
    let fake = speaking(printed(NODE_PROTOCOL));
    let (builder, _) = builder_with(&fake, home.path(), AuraBinary::Upload(binary.clone()));

    let err = builder.ensure_base().await.expect_err("refused");
    assert!(
        matches!(&err, CloudError::StaleBinary { has, needs, .. }
            if *has == NODE_PROTOCOL - 1 && *needs == NODE_PROTOCOL),
        "{err:?}"
    );
    assert!(err.to_string().contains("scripts/build-cloud-binary.sh"));
    assert!(
        fake.calls_matching("Create(").is_empty(),
        "{:?}",
        fake.calls()
    );
    let digest = binary_digest(&binary).expect("digest");
    assert_eq!(builder.refused_binary(), Some(digest));
}

#[tokio::test]
async fn a_binary_the_builder_refused_is_refused_at_once_until_it_changes() {
    let home = tempfile::tempdir().expect("home");
    let binary = fake_binary(home.path(), 34);
    let protocol = Arc::new(AtomicU32::new(NODE_PROTOCOL - 1));
    let fake = speaking_as(&protocol);
    let (builder, ledger) = builder_with(&fake, home.path(), AuraBinary::Upload(binary.clone()));

    let first = builder
        .ensure_base()
        .await
        .expect_err("the builder refuses it");
    assert!(matches!(first, CloudError::StaleBinary { .. }), "{first:?}");
    assert_eq!(fake.calls_matching("Create(").len(), 1);

    // Starts launched together: none makes a builder of its own.
    let start = || builder.ensure_base();
    let (a, b, c) = tokio::join!(start(), start(), start());
    for refused in [a, b, c] {
        assert!(
            matches!(refused, Err(CloudError::StaleBinary { has, .. }) if has == NODE_PROTOCOL - 1),
            "{refused:?}"
        );
    }
    assert_eq!(fake.calls_matching("Create(").len(), 1, "no second builder");
    assert_eq!(
        builder.refused_binary(),
        Some(binary_digest(&binary).expect("digest"))
    );
    assert_eq!(ledger.events("0://cloud/project/base").len(), 1);

    // A new build of it is tried, and once it works the refusal is gone.
    let mut bytes = std::fs::read(&binary).expect("read");
    bytes.extend_from_slice(b"\0rebuilt");
    std::fs::write(&binary, bytes).expect("write");
    protocol.store(NODE_PROTOCOL, Ordering::SeqCst);
    builder.ensure_base().await.expect("built");
    assert_eq!(fake.calls_matching("Create(").len(), 2);
    assert_eq!(builder.refused_binary(), None);
}

#[tokio::test]
async fn a_cached_base_does_not_read_the_binary() {
    let home = tempfile::tempdir().expect("home");
    let binary = fake_binary(home.path(), 34);
    let fake = speaking(printed(NODE_PROTOCOL));
    let (builder, _) = builder_with(&fake, home.path(), AuraBinary::Upload(binary.clone()));
    let built = builder.ensure_base().await.expect("built");

    std::fs::remove_file(&binary).expect("remove");
    assert_eq!(builder.ensure_base().await.expect("cached"), built);
}

#[tokio::test]
async fn a_refused_binary_is_rebuilt_and_the_next_start_takes_the_new_one() {
    let home = tempfile::tempdir().expect("home");
    let binary = home.path().join("aura");
    speaking_stub(&binary, NODE_PROTOCOL - 1);
    let script = home.path().join("build.sh");
    std::fs::write(
        &script,
        format!("printf '#!/bin/sh\\necho {NODE_PROTOCOL}\\n' > \"$AURA_CLOUD_BINARY_OUT\"\n"),
    )
    .expect("write script");
    let fake = speaking(printed(NODE_PROTOCOL));
    let builder = Arc::new(
        SnapshotBuilder::new(
            Arc::new(fake.clone()),
            Arc::new(MemoryLedger::default()),
            SnapshotSettings {
                install: "inst-1".to_string(),
                size: MachineSize::S4x16,
                isolated: true,
                aura_version: "0.1.0".to_string(),
                binary: AuraBinary::Upload(binary.clone()),
                request_builds: false,
                light_first: false,
            },
            home.path().join("cloud"),
        )
        .rebuilding_with(script),
    );
    let (boot, mut shown) = crate::boot::BootReporter::channel();

    let err = builder
        .ensure_base_reported(&boot)
        .await
        .expect_err("refused");
    assert!(matches!(err, CloudError::StaleBinary { .. }), "{err:?}");
    let mut said_rebuilding = false;
    while let Ok(event) = shown.try_recv() {
        if let crate::boot::BootEvent::Fact { key, value } = event {
            said_rebuilding |= key == "cloud binary" && value.contains("build.log");
        }
    }
    assert!(said_rebuilding, "the console says it rebuilds");
    for _ in 0..500 {
        if builder.binary_rebuild_log().is_none() {
            break;
        }
        tokio::time::sleep(Duration::from_millis(10)).await;
    }
    assert_eq!(builder.binary_rebuild_log(), None, "the rebuild ended");

    builder.ensure_base().await.expect("built with the new one");
    assert_eq!(fake.calls_matching("Create(").len(), 1);
    assert_eq!(builder.refused_binary(), None);
}
