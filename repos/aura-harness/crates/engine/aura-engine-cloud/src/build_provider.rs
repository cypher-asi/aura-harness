//! The build provider's machine (`BLD1`, `docs/aura-in-the-cloud.md` §3
//! and P2): one boxd machine per install and source repository whose node
//! keeps a mirror of origin and builds cloud builds on request
//! (`build_cache::provider`), sleeping when idle.
//!
//! ## Invariants
//!
//! - An install has at most one provider per repository, found by its
//!   labels ([`LABEL_ROLE`] = [`ROLE_BUILD_PROVIDER`], [`LABEL_REPO`] = the
//!   repository's tag, [`LABEL_INSTALL`]), so the agents' orphan sweep,
//!   which only takes `agent` machines, never removes it.
//! - Its GitHub token is its own read-only (`contents: read`) one, reaching
//!   it only as the boxd secret in [`ProviderPlan::secrets`]
//!   ([`crate::names::repo_read_secret`]); never the agents' write token. A
//!   provider found running or asleep is given its secrets again and made
//!   to drop [`ProviderPlan::revoked`] (one made before listed the write
//!   secret), best effort.
//! - It hibernates after [`IDLE_SECS`] with nothing to do; its own fetches
//!   don't count as activity.

use std::collections::BTreeMap;

use aura_config::MachineSize;

use crate::error::CloudResult;
use crate::names::{repo_tag, LABEL_INSTALL, LABEL_ROLE};
use crate::provider::{MachineInfo, MachineOrigin, NewMachine, VmProvider};
use crate::queue_runner::{is_asleep, Provisioned, LABEL_REPO};

/// [`LABEL_ROLE`] of build provider machines.
pub const ROLE_BUILD_PROVIDER: &str = "build-provider";
/// Idle seconds before the provider hibernates.
pub const IDLE_SECS: u32 = 30 * 60;
/// The size a provider asks for: 8 vCPU builds aura's release in minutes.
pub const SIZE: MachineSize = MachineSize::S8x32;

/// What the hub needs to make a provider's machine.
#[derive(Debug, Clone, PartialEq)]
pub struct ProviderPlan {
    /// Its machine's size
    pub size: MachineSize,
    /// This install's id, labelled on every machine it makes
    pub install: String,
    /// The repository it builds, `owner/name`
    pub repo: String,
    /// What the machine boots from: the base snapshot
    pub origin: MachineOrigin,
    /// The boxd secrets it gets: the repository's read-only GitHub token
    pub secrets: Vec<String>,
    /// The boxd secrets it must not list: the agents' write token
    pub revoked: Vec<String>,
}

/// The name of `install`'s provider for `repo`.
#[must_use]
pub fn provider_name(install: &str, repo: &str) -> String {
    let install: String = install
        .chars()
        .filter(char::is_ascii_alphanumeric)
        .take(6)
        .collect::<String>()
        .to_ascii_lowercase();
    format!("aura-builds-{install}-{}", repo_tag(repo))
}

/// The label selector of `install`'s provider for `repo`.
#[must_use]
pub fn selector(install: &str, repo: &str) -> [String; 3] {
    [
        format!("{LABEL_ROLE}={ROLE_BUILD_PROVIDER}"),
        format!("{LABEL_REPO}={}", repo_tag(repo)),
        format!("{LABEL_INSTALL}={install}"),
    ]
}

/// `install`'s provider for `repo`, asleep or not.
///
/// # Errors
/// boxd refused or couldn't be reached.
pub async fn find_provider(
    provider: &dyn VmProvider,
    install: &str,
    repo: &str,
) -> CloudResult<Option<MachineInfo>> {
    Ok(provider
        .list(&selector(install, repo))
        .await?
        .into_iter()
        .next())
}

/// The provider's size: [`SIZE`] when the org's quota allows it, else the
/// largest it does.
#[must_use]
pub fn choose_size(offer: &crate::sizes::SizeOffer) -> MachineSize {
    if offer.allows(SIZE) {
        SIZE
    } else {
        offer.largest()
    }
}

/// Make sure `plan`'s provider is awake: found by its labels and woken if
/// it sleeps, else made; its idle policy and bot check set each time.
///
/// # Errors
/// boxd refused or couldn't be reached.
pub async fn ensure_provider(
    provider: &dyn VmProvider,
    plan: &ProviderPlan,
) -> CloudResult<Provisioned> {
    let provisioned = match find_provider(provider, &plan.install, &plan.repo).await? {
        Some(machine) if is_asleep(&machine.status) => {
            provider.wake(&machine.name).await?;
            sync_secrets(provider, &machine.name, plan).await;
            Provisioned::Woken(machine)
        }
        Some(machine) => {
            sync_secrets(provider, &machine.name, plan).await;
            Provisioned::Running(machine)
        }
        None => {
            let created = provider.create(&new_machine(plan), &plan.origin).await?;
            tracing::info!(machine = %created.name, size = %plan.size, "Created the build provider");
            Provisioned::Created(created)
        }
    };
    if let Provisioned::Created(machine)
    | Provisioned::Woken(machine)
    | Provisioned::Running(machine) = &provisioned
    {
        provider
            .set_auto_hibernate(&machine.name, IDLE_SECS)
            .await?;
        provider.set_auto_suspend(&machine.name, 0).await?;
        provider
            .set_idle_ignore_outbound(&machine.name, true)
            .await?;
        provider.set_bot_protection(&machine.name, false).await?;
    }
    Ok(provisioned)
}

/// Make the found provider `machine` list `plan`'s secrets and none it
/// revokes. Best effort: a failure is logged and the start goes on.
async fn sync_secrets(provider: &dyn VmProvider, machine: &str, plan: &ProviderPlan) {
    if !plan.secrets.is_empty() {
        if let Err(error) = provider.attach_secrets(machine, &plan.secrets).await {
            tracing::warn!(%machine, %error, "Could not give the build provider its secrets");
        }
    }
    if !plan.revoked.is_empty() {
        if let Err(error) = provider.detach_secrets(machine, &plan.revoked).await {
            tracing::warn!(%machine, %error, "Could not take the agents' GitHub secret from the build provider");
        }
    }
}

fn new_machine(plan: &ProviderPlan) -> NewMachine {
    let mut machine = NewMachine::named(provider_name(&plan.install, &plan.repo));
    machine.size = plan.size;
    machine.labels = BTreeMap::from([
        (LABEL_INSTALL.to_string(), plan.install.clone()),
        (LABEL_ROLE.to_string(), ROLE_BUILD_PROVIDER.to_string()),
        (LABEL_REPO.to_string(), repo_tag(&plan.repo)),
    ]);
    machine.secrets.clone_from(&plan.secrets);
    machine
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::fake::FakeProvider;
    use crate::provider::MachineStatus;

    fn plan() -> ProviderPlan {
        ProviderPlan {
            size: SIZE,
            install: "Inst-1234567".into(),
            repo: "cypher-asi/aura-harness".into(),
            origin: MachineOrigin::Fresh,
            secrets: Vec::new(),
            revoked: Vec::new(),
        }
    }

    /// A provider made before it had a read-only token listed the agents'
    /// write secret: found again, it lists its own and drops that one.
    #[tokio::test]
    async fn a_found_provider_gets_its_read_secret_and_loses_the_write_one() {
        let fake = FakeProvider::new();
        let (read, write) = ("AURA_GHR_INST12_0A1B2C3D", "AURA_GH_INST12_0A1B2C3D");
        for name in [read, write] {
            let secret = crate::provider::HostSecret {
                name: name.to_string(),
                value: zeroize::Zeroizing::new("token".to_string()),
                domains: vec!["github.com".to_string()],
                replace_in: Vec::new(),
            };
            fake.set_secret(&secret).await.expect("secret");
        }
        let old = ProviderPlan {
            secrets: vec![write.to_string()],
            ..plan()
        };
        let Provisioned::Created(machine) = ensure_provider(&fake, &old).await.expect("made")
        else {
            panic!("not created");
        };
        assert_eq!(fake.machine_secrets(&machine.name), [write]);
        let now = ProviderPlan {
            secrets: vec![read.to_string()],
            revoked: vec![write.to_string()],
            ..plan()
        };
        assert!(matches!(
            ensure_provider(&fake, &now).await.expect("found"),
            Provisioned::Running(_)
        ));
        assert_eq!(fake.machine_secrets(&machine.name), [read]);
        assert_eq!(fake.calls_matching("DetachSecrets(").len(), 1);

        fake.set_status(&machine.name, MachineStatus::Hibernated);
        ensure_provider(&fake, &now).await.expect("woken");
        assert_eq!(fake.machine_secrets(&machine.name), [read]);
    }

    #[tokio::test]
    async fn a_provider_is_made_once_then_found_and_woken() {
        let fake = FakeProvider::new();
        let made = ensure_provider(&fake, &plan()).await.expect("made");
        let Provisioned::Created(machine) = made else {
            panic!("not created: {made:?}");
        };
        assert_eq!(
            machine.name,
            provider_name("Inst-1234567", "cypher-asi/aura-harness")
        );
        assert!(machine.name.starts_with("aura-builds-inst12-"));
        let labels = fake.machine(&machine.name).expect("there").labels;
        assert_eq!(
            labels.get(LABEL_ROLE).map(String::as_str),
            Some(ROLE_BUILD_PROVIDER)
        );
        assert!(matches!(
            ensure_provider(&fake, &plan()).await.expect("found"),
            Provisioned::Running(_)
        ));
        fake.set_status(&machine.name, MachineStatus::Hibernated);
        assert!(matches!(
            ensure_provider(&fake, &plan()).await.expect("woken"),
            Provisioned::Woken(_)
        ));
        assert_eq!(fake.machine_names().len(), 1);
        let other = ProviderPlan {
            install: "other".into(),
            ..plan()
        };
        assert!(
            find_provider(&fake, &other.install, &other.repo)
                .await
                .expect("list")
                .is_none(),
            "another install's provider isn't this one's"
        );
    }
}
