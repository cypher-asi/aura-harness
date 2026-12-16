//! The base snapshot follows aura's node protocol, not its build: a new
//! build of the hub's aura leaves the base (and the project snapshots on
//! it) as they are, and new machines get the build before their first
//! claim instead.

use super::ensure::base_key;
use super::tests::{builder_with, fake_binary, printed, speaking};
use super::*;
use crate::fake::FakeProvider;
use aura_core_protocol::cloud::NODE_PROTOCOL;

#[tokio::test]
async fn a_new_aura_build_leaves_the_base_as_it_is() {
    let home = tempfile::tempdir().expect("home");
    let binary = fake_binary(home.path(), 34);
    let fake: FakeProvider = speaking(printed(NODE_PROTOCOL));
    let (builder, _) = builder_with(&fake, home.path(), AuraBinary::Upload(binary.clone()));
    let first = builder.ensure_base().await.expect("built");
    let built_with = binary_digest(&binary).expect("digest");
    assert_eq!(first.aura_build.as_deref(), Some(built_with.as_str()));

    // A rebuild of the cloud build: other bytes, the same protocol.
    let mut bytes = std::fs::read(&binary).expect("read");
    bytes.extend_from_slice(b"\0another build");
    std::fs::write(&binary, bytes).expect("write");
    assert_ne!(binary_digest(&binary).expect("digest"), built_with);

    let again = builder.ensure_base().await.expect("cached");
    assert_eq!(again, first, "not rebuilt for a new build");
    assert_eq!(fake.calls_matching("SaveSnapshot(").len(), 1);
}

#[test]
fn a_new_node_protocol_rebuilds_the_base() {
    let base = |protocol| base_fingerprint(MachineSize::S4x16, &base_key("0.1.0", protocol));
    assert_eq!(base(NODE_PROTOCOL), base(NODE_PROTOCOL));
    assert_ne!(base(NODE_PROTOCOL), base(NODE_PROTOCOL + 1));
    assert_ne!(
        base_fingerprint(MachineSize::S4x16, &base_key("0.1.0", 1)),
        base_fingerprint(MachineSize::S4x16, &base_key("0.2.0", 1)),
        "a new aura version still does"
    );
}

#[tokio::test]
async fn a_project_snapshot_has_its_bases_aura_build() {
    let home = tempfile::tempdir().expect("home");
    let binary = fake_binary(home.path(), 34);
    let fake = speaking(printed(NODE_PROTOCOL));
    let (builder, _) = builder_with(&fake, home.path(), AuraBinary::Upload(binary.clone()));
    let dir = super::tests::project();
    let record = builder
        .ensure_project("p1", dir.path(), None, false)
        .await
        .expect("built");
    let built_with = binary_digest(&binary).expect("digest");
    assert_eq!(record.aura_build.as_deref(), Some(built_with.as_str()));
}
