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
        revoked: Vec::new(),
    }
}

/// The provider's plan names its own read-only secret, holding a read
/// token, and revokes the agents' write secret, which it never syncs.
#[tokio::test]
async fn the_provider_gets_the_read_secret_never_the_write_one() {
    let (hub, fake, _starts, _dir) = hub_with_base().await;
    let tokens = std::sync::Arc::new(crate::github::FakeRepoTokens::new("aura-agents"));
    hub.set_repo_tokens(Some(tokens.clone()));
    let repo = crate::github::RepoRef::from_full_name("o/r").expect("repo");
    tokens.install(
        &repo,
        "ghs_one",
        aura_core_types::time::now_ms() + 3_600_000,
    );

    let access = hub.provider_access(&repo).await.expect("access");
    assert!(access.secret.starts_with("AURA_GHR_"), "{}", access.secret);
    assert_eq!(
        fake.secret_value(&access.secret).as_deref(),
        Some("read:ghs_one")
    );
    assert_eq!(access.revoked, hub.repo_sync().secret_name(&repo));
    assert_eq!(fake.secret_value(&access.revoked), None);
    assert_eq!(tokens.mints(&repo), 0, "no write token is minted for it");
    assert_eq!(access.binding.canonical, repo);
    assert_eq!(
        hub.repo_sync().reader().synced(),
        [repo],
        "the hub's tick keeps it fresh"
    );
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
