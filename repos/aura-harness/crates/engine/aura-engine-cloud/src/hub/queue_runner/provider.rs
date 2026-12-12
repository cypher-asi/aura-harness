//! Starting the build provider (`BLD1`, `docs/aura-in-the-cloud.md` P2)
//! from the hub: its machine from the base snapshot at the size the
//! org's quota allows, the hub's build on it, its node a systemd unit, a
//! claim with the repository's git access, the mirror cloned, and its
//! spec written, from which its node runs the provider's publisher
//! (`build_cache::provider`).
//!
//! It follows the runner's start (`hub/queue_runner.rs`) step for step,
//! and shares its helpers; it starts no queue and installs no container
//! engine.
//!
//! ## Invariants
//!
//! - Only with `AURA_BUILD_SOURCE=cloud`; the app calls it then.
//! - The repository's token reaches the machine only as its boxd secret,
//!   and that is its own read-only (`contents: read`) token
//!   ([`crate::repos::RepoSync::reader`]), never the agents' write one,
//!   which a provider found from before is made to drop.
//! - The spec is written last, once the mirror is cloned, so the node
//!   never runs the publisher over a missing clone.

use aura_core_protocol::cloud::NodeRole;
use aura_exec_merge_queue::runner::RunnerSpec;

use super::bound::required_binding;
use super::CloudHub;
use crate::boot::{BootReporter, BootStage};
use crate::build_cache::provider::{provider_spec, spec_path};
use crate::build_provider::{choose_size, ensure_provider, ProviderPlan};
use crate::error::{CloudError, CloudResult};
use crate::github::{BotIdentity, RepoRef};
use crate::machine_up::await_up;
use crate::provider::{MachineInfo, MachineOrigin};
use crate::queue_runner::{size_offer, Provisioned};
use crate::repos::RepoBinding;

/// A build provider the hub started.
#[derive(Debug, Clone)]
pub struct StartedProvider {
    /// Its machine
    pub machine: MachineInfo,
    /// Its mirror and cache, as its node runs them
    pub spec: RunnerSpec,
    /// The build its node said it runs at its claim
    pub build: Option<String>,
}

/// What [`CloudHub::provider_access`] gives a build provider.
#[derive(Debug, Clone)]
pub(in crate::hub) struct ProviderAccess {
    /// Its read-only token's secret ([`crate::names::repo_read_secret`])
    pub(in crate::hub) secret: String,
    /// The agents' write secret, which it must not list
    pub(in crate::hub) revoked: String,
    /// The repository's verified binding, shared with the agents
    pub(in crate::hub) binding: RepoBinding,
    /// The App's bot, for its git identity
    pub(in crate::hub) identity: Option<BotIdentity>,
}

impl CloudHub {
    /// Start the build provider of `repo` (the hub's own source
    /// repository), whose target is `target`: find, wake or make its
    /// machine, claim it, clone the mirror and write its spec.
    ///
    /// # Errors
    ///
    /// Builds come from this computer (`AURA_BUILD_SOURCE=local`), or a
    /// step fails: boxd, the claim or the clone. Machines then get the
    /// pushed build, as before.
    pub async fn start_build_provider(
        &self,
        repo: &RepoRef,
        target: &str,
        boot: &BootReporter,
    ) -> CloudResult<StartedProvider> {
        if self.config().build_source != aura_config::BuildSource::Cloud {
            return Err(CloudError::InvalidResponse {
                op: "build provider",
                message: "AURA_BUILD_SOURCE is local".to_string(),
            });
        }
        let start = self.start_provider(repo, target, boot);
        super::within(super::START_TIMEOUT, "build provider start", start).await
    }

    async fn start_provider(
        &self,
        repo: &RepoRef,
        target: &str,
        boot: &BootReporter,
    ) -> CloudResult<StartedProvider> {
        let base = self.snapshots.ensure_base_reported(boot).await?;
        let access = self.provider_access(repo).await?;
        let offer = size_offer(self.fleet.provider().as_ref()).await;
        let plan = ProviderPlan {
            size: choose_size(&offer),
            install: self.placements.lock().install.clone(),
            repo: repo.full_name(),
            origin: MachineOrigin::Snapshot(base.name.clone()),
            secrets: vec![access.secret.clone()],
            revoked: vec![access.revoked],
        };
        let (machine, quiet) = self.provider_machine(&plan, boot).await?;
        let binding = access.binding;
        let git = Self::git_claim(
            Some(target),
            Some(&binding.canonical),
            Some(access.secret),
            access.identity.as_ref(),
        );
        let claim = self
            .claim_runner(&machine, git, NodeRole::Provider, quiet, boot)
            .await?;
        let spec = provider_spec(&machine.name, &repo.full_name());
        self.clone_repo(
            &machine.name,
            (repo, &binding, target),
            &spec,
            "the build provider",
        )
        .await?;
        self.write_provider_spec(&machine.name, &spec).await?;
        tracing::info!(machine = %machine.name, repo = %repo.full_name(), "Started the build provider");
        Ok(StartedProvider {
            machine,
            spec,
            build: claim.build,
        })
    }

    /// The provider's GitHub access to `repo`: its own read-only secret,
    /// synced now, under the writer's pin, and the agents' write secret,
    /// which it must not list.
    pub(in crate::hub) async fn provider_access(
        &self,
        repo: &RepoRef,
    ) -> CloudResult<ProviderAccess> {
        let writer = self.repo_sync();
        let reader = writer.reader();
        let status = reader.ensure(repo).await?;
        let binding = required_binding(&reader, repo).await?;
        Ok(ProviderAccess {
            secret: status.secret,
            revoked: writer.secret_name(repo),
            binding,
            identity: reader.identity().await,
        })
    }

    /// The provider's machine as `plan` says, up, at its size and with its
    /// node running under systemd, and whether nothing runs on it yet.
    pub(in crate::hub) async fn provider_machine(
        &self,
        plan: &ProviderPlan,
        boot: &BootReporter,
    ) -> CloudResult<(MachineInfo, bool)> {
        let provider = self.fleet.provider();
        let (machine, quiet) = match ensure_provider(provider.as_ref(), plan).await? {
            Provisioned::Created(machine) | Provisioned::Woken(machine) => (machine, true),
            Provisioned::Running(machine) => (machine, false),
            Provisioned::Disabled => {
                return Err(CloudError::InvalidResponse {
                    op: "build provider",
                    message: "the provider is off".to_string(),
                })
            }
        };
        await_up(provider.as_ref(), &machine.name, BootStage::Create, boot).await?;
        self.start_node_at_boot(&machine.name).await;
        let machine = self.sized(machine, plan.size, boot).await?;
        if self.fleet.start_node_unless_up(&machine.name).await? {
            tracing::info!(machine = %machine.name, "Started the build provider's node: it didn't answer on its machine");
        }
        Ok((machine, quiet))
    }

    /// Write `spec` where the provider's node finds it.
    pub(in crate::hub) async fn write_provider_spec(
        &self,
        machine: &str,
        spec: &RunnerSpec,
    ) -> CloudResult<()> {
        let json = serde_json::to_vec_pretty(spec).map_err(|err| CloudError::InvalidResponse {
            op: "build provider",
            message: err.to_string(),
        })?;
        let path = spec_path().display().to_string();
        self.fleet.provider().upload(machine, &path, json).await?;
        Ok(())
    }
}

impl CloudHub {
    /// Start the build provider of the source tree this hub was built
    /// from (`scripts/build-cloud-binary.sh`'s repository), when builds
    /// come from the cloud. `None` when they don't, or the hub has no
    /// source tree on GitHub (an installed hub): machines then get the
    /// pushed build.
    ///
    /// # Errors
    /// As [`Self::start_build_provider`].
    pub async fn start_own_build_provider(
        &self,
        boot: &BootReporter,
    ) -> CloudResult<Option<StartedProvider>> {
        if self.config().build_source != aura_config::BuildSource::Cloud {
            return Ok(None);
        }
        if let Some(why) = crate::zid_gate::zid_refusal(self.config(), &self.current_owner()) {
            tracing::info!(%why, "The build provider isn't started");
            return Ok(None);
        }
        let Some(root) = crate::snapshots::source_script()
            .as_deref()
            .and_then(std::path::Path::parent)
            .and_then(std::path::Path::parent)
            .map(std::path::Path::to_path_buf)
        else {
            tracing::info!(
                "No source tree: the build provider isn't started; machines get the pushed build"
            );
            return Ok(None);
        };
        let Some(slug) = aura_exec_merge_queue::forge::origin_slug(&root).await else {
            tracing::info!("The source tree isn't on GitHub: the build provider isn't started");
            return Ok(None);
        };
        let repo = RepoRef {
            owner: slug.owner.clone(),
            name: slug.name.clone(),
        };
        let target = aura_exec_merge_queue::resolve_target(&root).await;
        let started = self.start_build_provider(&repo, &target, boot).await?;
        self.hand_tips_to_provider(&repo.full_name()).await;
        Ok(Some(started))
    }

    /// Tell this install's awake runners of `repo` that the provider builds
    /// its tips now (`build_cache::provider::PROVIDER_UP`). Best effort: a
    /// runner that misses it only builds a tip the provider builds too.
    async fn hand_tips_to_provider(&self, repo: &str) {
        use crate::names::{repo_tag, LABEL_INSTALL, LABEL_ROLE};
        use crate::queue_runner::{runner_spec, LABEL_REPO, ROLE_QUEUE_RUNNER};
        let provider = self.fleet.provider();
        let install = self.placements.lock().install.clone();
        let selector = [
            format!("{LABEL_ROLE}={ROLE_QUEUE_RUNNER}"),
            format!("{LABEL_REPO}={}", repo_tag(repo)),
            format!("{LABEL_INSTALL}={install}"),
        ];
        let Ok(runners) = provider.list(&selector).await else {
            return;
        };
        for runner in runners
            .iter()
            .filter(|r| r.status == crate::provider::MachineStatus::Running)
        {
            let cache = crate::build_cache::cache_dir(&runner_spec(&runner.name, repo));
            let marker = cache.join(crate::build_cache::provider::PROVIDER_UP);
            let path = marker.display().to_string();
            if let Err(error) = provider.upload(&runner.name, &path, Vec::new()).await {
                tracing::info!(runner = %runner.name, %error, "Could not tell the merge queue runner the provider builds tips");
            }
        }
    }
}
