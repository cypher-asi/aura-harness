//! The build provider's machine comes up as the runner's does: from the
//! base snapshot, resized with its node started again, idle policy set,
//! and its spec written where its node finds it.

use super::queue_runner::hub_with_base;
use super::*;
use crate::build_cache::provider::{provider_spec, read_spec, spec_path, PROVIDER_HOME};
use crate::build_provider::{ProviderPlan, ROLE_BUILD_PROVIDER, SIZE};
use crate::names::LABEL_ROLE;
use crate::provider::MachineOrigin;
use std::sync::atomic::Ordering;

fn plan() -> ProviderPlan {
    ProviderPlan {
        size: SIZE,
        install: "i1".into(),
        repo: "o/r".into(),
        origin: MachineOrigin::Snapshot("aura-base".into()),
        secrets: Vec::new(),
    }
}

#[tokio::test]
async fn a_provider_machine_is_made_resized_and_its_node_started() {
    let (hub, fake, starts, _dir) = hub_with_base().await;
    let (machine, quiet) = hub
        .provider_machine(&plan(), &BootReporter::none())
        .await
        .expect("provider machine");
    assert!(quiet);
    assert_eq!(machine.vcpu, SIZE.vcpu());
    assert_eq!(starts.load(Ordering::SeqCst), 1);
    let labels = fake.machine(&machine.name).expect("made").labels;
    assert_eq!(
        labels.get(LABEL_ROLE).map(String::as_str),
        Some(ROLE_BUILD_PROVIDER)
    );
    assert!(
        !fake.calls_matching("SetAutoHibernate(").is_empty(),
        "it sleeps when idle"
    );
    let (again, quiet) = hub
        .provider_machine(&plan(), &BootReporter::none())
        .await
        .expect("found");
    assert_eq!(again.name, machine.name);
    assert!(!quiet, "found running");
}

#[tokio::test]
async fn the_providers_spec_is_written_where_its_node_reads_it() {
    let (hub, fake, _starts, _dir) = hub_with_base().await;
    let (machine, _) = hub
        .provider_machine(&plan(), &BootReporter::none())
        .await
        .expect("provider machine");
    let spec = provider_spec(&machine.name, "o/r");
    hub.write_provider_spec(&machine.name, &spec)
        .await
        .expect("written");
    let bytes = fake
        .file(&machine.name, &spec_path().display().to_string())
        .expect("the spec");
    let local = tempfile::tempdir().expect("tempdir");
    let path = local.path().join("provider.json");
    std::fs::write(&path, bytes).expect("write");
    assert_eq!(
        read_spec(&path, std::path::Path::new(PROVIDER_HOME)),
        Some(spec)
    );
}
