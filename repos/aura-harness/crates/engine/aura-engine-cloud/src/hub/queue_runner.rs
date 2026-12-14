//! Starting the merge queue's cloud runner from the hub
//! (`docs/merge-queue-runner.md` §3): its machine at the size the org's
//! quota allows, the hub's aura build on it, a claim keyed by the
//! machine's name, the repository cloned there, and the runner started.
//!
//! The machine starts from the base snapshot (toolchain, `gh`, the node),
//! which is captured at one size, so a new runner is resized to its own
//! after it comes up. boxd reboots it for that, and the node the snapshot
//! had running doesn't come back, so a runner whose node doesn't answer
//! has it started before its claim. Before the resize its node is made a
//! systemd service ([`crate::queue_runner::boot`]): from then on every
//! boot starts it, and it starts the runner it kept the spec of. The
//! repository's GitHub tokens reach it only as boxd secrets, its own with
//! `workflows` write first ([`land`]).
//!
//! A runner made, or woken from sleep, whose node runs another aura than
//! the hub's cloud build gets the hub's before it starts: the runner lands
//! with the merge queue the user runs. One found running may be landing,
//! so it keeps its build, and says so ([`StartedRunner::outdated`]): the
//! hub recycles it once it is idle or stuck. A runner on the hub's build
//! when linked becomes outdated when the hub rebuilds its own after: the
//! app asks every poll ([`CloudHub::runner_outdated_now`]).
//!
//! A runner is recycled ([`CloudHub::recycle_queue_runner`]) by putting
//! its machine to sleep and starting it again, never by asking its node:
//! a stuck node, or one of a build without the call, can't be relied on
//! to answer. Hibernation ends every process on the machine and keeps
//! its disk (the clone, the cache, the queue file), and the wake installs
//! the hub's build. The runner's processor then recovers its queue.
//!
//! A start (and so a recycle) ends within [`START_TIMEOUT`]: the app
//! awaits it in the loop that polls and supervises the runner.

use std::collections::BTreeMap;
use std::time::Duration;

use aura_config::{MachineSize, QueueRunnerConfig};
use aura_core_protocol::cloud::{GitClaim, NodeRole};
use aura_exec_merge_queue::runner::{CheckConfinement, RunnerSpec};

use super::repository_refresh::refresh_script;
use crate::repos::RepoBinding;

use super::node_client::NodeClient;
use super::CloudHub;
use crate::boot::{BootReporter, BootStage};
use crate::error::{CloudError, CloudResult};
use crate::github::RepoRef;
use crate::machine_up::await_up;
use crate::provider::{MachineInfo, MachineOrigin};
use crate::queue_runner::boot::{install_unit_script, NODE_UNIT, NO_SYSTEMD};
use crate::queue_runner::{
    choose_size, ensure_runner, runner_spec, size_offer, Provisioned, RunnerPlan,
};

mod bound;
mod build;
mod candidate;
mod disk;
mod land;
mod provider;
mod reconnect;
mod replace;
mod target;
mod tools;

use bound::{required_binding, start_bound};

pub use crate::managed::candidate::ManagedCandidate;
use build::RunnerClaim;
pub use build::{other_build, BuildNow, HubBuild};
pub use provider::StartedProvider;

/// Longest the runner's first clone may take.
const CLONE_TIMEOUT: Duration = Duration::from_secs(20 * 60);
/// Longest installing the node's systemd unit may take.
const UNIT_TIMEOUT: Duration = Duration::from_secs(2 * 60);
/// Longest a recycled runner's machine may take to go to sleep.
const SLEEP_WAIT: Duration = Duration::from_secs(3 * 60);
/// How often its state is read while it does.
const SLEEP_POLL: Duration = Duration::from_secs(2);
/// Longest a whole start of the runner may take: a base snapshot build,
/// a cold clone and the runner's own start, with room to spare.
pub const START_TIMEOUT: Duration = Duration::from_secs(60 * 60);

/// A runner the hub started.
#[derive(Debug, Clone)]
pub struct StartedRunner {
    fence: Option<crate::managed::reconnect::Fence>,
    /// Its machine
    pub machine: MachineInfo,
    /// Its node, as the hub calls it
    pub client: NodeClient,
    /// What it runs
    pub spec: RunnerSpec,
    /// The size it was asked for
    pub size: MachineSize,
    /// The hub's cloud build, when its node runs another: it was found
    /// running, or the install failed
    pub outdated: Option<String>,
    /// The build its node said it runs at its claim
    pub build: Option<String>,
    /// The hub's cloud build then: one that differs later was rebuilt
    /// since, and the runner is outdated against it
    /// ([`CloudHub::runner_outdated_now`])
    pub hub_build: HubBuild,
}

impl CloudHub {
    /// Start `repo`'s merge queue runner as `config` says: find, wake or
    /// make its machine, claim it, clone the repository on it and start
    /// the runner. `target` is the branch it lands on.
    ///
    /// # Errors
    ///
    /// The runner is off, or a step fails: boxd, the claim, the clone or
    /// the runner's start, or the whole took longer than
    /// [`START_TIMEOUT`]. The hub then keeps the queue.
    pub async fn start_queue_runner(
        &self,
        repo: &RepoRef,
        target: &str,
        config: &QueueRunnerConfig,
        boot: &BootReporter,
    ) -> CloudResult<StartedRunner> {
        if let Some(provider) = &self.managed {
            return self.attach_runner(provider, repo, target).await;
        }
        let start = self.start_runner(repo, target, config, boot);
        within(START_TIMEOUT, "queue runner start", start).await
    }

    async fn start_runner(
        &self,
        repo: &RepoRef,
        target: &str,
        config: &QueueRunnerConfig,
        boot: &BootReporter,
    ) -> CloudResult<StartedRunner> {
        let base = self.snapshots.ensure_base_reported(boot).await?;
        let repos = self.repo_sync();
        let secrets = self.runner_secrets(repo).await?;
        let binding = required_binding(&repos, repo).await?;
        let identity = repos.identity().await;
        let plan = self
            .runner_plan(repo, config, &base.name, secrets.both())
            .await;
        let size = plan.size;
        let (machine, quiet) = self.runner_machine(&plan, boot).await?;
        let access = (target, &binding, identity.as_ref());
        let claim = self
            .claim_landing(&machine, access, &secrets, quiet, boot)
            .await?;
        let mut spec = runner_spec(&machine.name, &repo.full_name());
        spec.repository_id = Some(binding.id);
        spec.checks = checks_for(config, &machine.name);
        self.clone_on(&machine.name, (repo, &binding, target), &spec)
            .await?;
        // The fleet renews the claim's token in this cell before it runs
        // out, and on every re-claim: the link holding it isn't cut.
        let client = NodeClient::renewable(machine.name.clone(), machine.url(), claim.token);
        // An unbound runner (a build from before the ID check) is linked
        // all the same: it lands either way, and a linked one is upgraded
        // onto the hub's build between entries (`bound.rs`).
        let bound = start_bound(&client, &spec, binding.id).await?;
        tracing::info!(machine = %machine.name, %size, outdated = build::outdated_said(claim.outdated.is_some(), &claim.hub), bound, "The merge queue runner is up");
        Ok(StartedRunner {
            fence: None,
            machine,
            client,
            spec,
            size,
            outdated: claim.outdated,
            build: claim.build,
            hub_build: claim.hub,
        })
    }

    /// Start `repo`'s runner afresh on its machine `machine`: put the
    /// machine to sleep, which ends whatever its node was stuck in, then
    /// start the runner as [`Self::start_queue_runner`] does a sleeping
    /// one, on the hub's build.
    ///
    /// # Errors
    ///
    /// boxd refused, the machine didn't go to sleep within
    /// [`SLEEP_WAIT`], or the start failed.
    pub async fn recycle_queue_runner(
        &self,
        machine: &str,
        (repo, target): (&RepoRef, &str),
        config: &QueueRunnerConfig,
        boot: &BootReporter,
    ) -> CloudResult<StartedRunner> {
        if self.managed.is_some() {
            return Err(crate::managed::reconnect::refused());
        }
        tracing::warn!(%machine, "Recycling the merge queue runner: its machine sleeps, then starts again");
        self.put_to_sleep(machine).await?;
        self.start_queue_runner(repo, target, config, boot).await
    }

    /// Hibernate `machine` and wait until boxd lists it asleep. One that
    /// is gone or asleep already is left as it is.
    pub(super) async fn put_to_sleep(&self, machine: &str) -> CloudResult<()> {
        let provider = self.fleet.provider();
        let asleep = |info: Option<MachineInfo>| {
            info.is_none_or(|info| crate::queue_runner::is_asleep(&info.status))
        };
        if asleep(provider.get(machine).await?) {
            return Ok(());
        }
        provider.hibernate(machine).await?;
        let deadline = tokio::time::Instant::now() + SLEEP_WAIT;
        loop {
            if asleep(provider.get(machine).await?) {
                return Ok(());
            }
            if tokio::time::Instant::now() >= deadline {
                return Err(CloudError::InvalidResponse {
                    op: "queue runner recycle",
                    message: format!("{machine} didn't go to sleep within 3 minutes"),
                });
            }
            tokio::time::sleep(SLEEP_POLL).await;
        }
    }

    /// The runner's machine as `plan` says, up, at its size and with its
    /// node running, and whether nothing runs on it yet: made or woken
    /// just now, rather than found running.
    pub(super) async fn runner_machine(
        &self,
        plan: &RunnerPlan,
        boot: &BootReporter,
    ) -> CloudResult<(MachineInfo, bool)> {
        let provider = self.fleet.provider();
        let (machine, quiet) = match ensure_runner(provider.as_ref(), plan).await? {
            Provisioned::Disabled => {
                return Err(CloudError::InvalidResponse {
                    op: "queue runner",
                    message: "AURA_QUEUE_RUNNER is off".to_string(),
                })
            }
            Provisioned::Created(machine) | Provisioned::Woken(machine) => (machine, true),
            Provisioned::Running(machine) => (machine, false),
        };
        await_up(provider.as_ref(), &machine.name, BootStage::Create, boot).await?;
        if quiet
            || !self
                .fleet
                .node_answers(&machine.name)
                .await
                .unwrap_or(false)
        {
            self.free_runner_space(&machine.name).await;
        }
        self.ensure_runner_tools(&machine.name).await;
        // Before the resize, whose reboot then starts the node under systemd.
        self.start_node_at_boot(&machine.name).await;
        let machine = self.sized(machine, plan.size, boot).await?;
        if self.fleet.start_node_unless_up(&machine.name).await? {
            tracing::info!(machine = %machine.name, "Started the merge queue runner's node: it didn't answer on its machine");
        }
        Ok((machine, quiet))
    }

    /// Claim the runner's `machine` with `git`: the token the hub calls
    /// it with, the build its node runs, and the hub's cloud build when
    /// its node runs another ([`other_build`]). A `quiet` machine (nothing
    /// runs on it yet) on another aura gets the hub's build first, unless a
    /// runner rejected it, and is claimed again; it keeps its own if that fails.
    async fn claim_runner(
        &self,
        machine: &MachineInfo,
        git: Option<GitClaim>,
        role: NodeRole,
        quiet: bool,
        boot: &BootReporter,
    ) -> CloudResult<RunnerClaim> {
        let (claimed, token) = self.fleet.claim_machine(machine, git.clone(), role).await?;
        if !quiet {
            return Ok(self.claimed(token, claimed.build).await);
        }
        let Some(binary) = self.runner_build_to_install(claimed.build.as_deref()).await else {
            let mut claim = self.claimed(token, claimed.build).await;
            claim.outdated = None;
            return Ok(claim);
        };
        let installed = self
            .fleet
            .install_before_claim(&machine.name, &binary, boot)
            .await;
        if let Err(error) = installed {
            tracing::warn!(machine = %machine.name, %error, "Could not give the merge queue runner the hub's aura build; it keeps its own");
        }
        let (claimed, token) = self.fleet.claim_machine(machine, git, role).await?;
        Ok(self.claimed(token, claimed.build).await)
    }

    /// The plan of `repo`'s runner: the size the org's quota allows, the
    /// base snapshot `base`, and the repository's token `secrets` (the
    /// runner's own first, [`land::RunnerSecrets::both`]).
    async fn runner_plan(
        &self,
        repo: &RepoRef,
        config: &QueueRunnerConfig,
        base: &str,
        secrets: Vec<String>,
    ) -> RunnerPlan {
        let offer = size_offer(self.fleet.provider().as_ref()).await;
        RunnerPlan {
            config: *config,
            size: choose_size(&offer, config),
            install: self.placements.lock().install.clone(),
            repo: repo.full_name(),
            origin: MachineOrigin::Snapshot(base.to_string()),
            secrets,
            env: BTreeMap::new(),
        }
    }

    /// `machine` at `size`: a machine made from the base snapshot comes up
    /// at the snapshot's size, and is resized (boxd reboots it) when that
    /// isn't the one asked for. A resize boxd refuses keeps the machine as
    /// it is, logged.
    async fn sized(
        &self,
        machine: MachineInfo,
        size: MachineSize,
        boot: &BootReporter,
    ) -> CloudResult<MachineInfo> {
        if machine.vcpu == size.vcpu() {
            return Ok(machine);
        }
        let provider = self.fleet.provider();
        if let Err(error) = provider.resize(&machine.name, size).await {
            tracing::warn!(machine = %machine.name, %size, %error, "Could not resize the merge queue runner; it keeps its size");
            return Ok(machine);
        }
        await_up(provider.as_ref(), &machine.name, BootStage::Create, boot).await?;
        Ok(provider.get(&machine.name).await?.unwrap_or(machine))
    }

    /// Clone the repository at `url` where `spec` keeps it, or fetch it
    /// when it is there already.
    ///
    /// A clone already there is first given the verified name, as a
    /// refresh does, under the same checks: a runner that slept through a
    /// rename starts on the new name, and one whose origin was pointed
    /// elsewhere is not started.
    async fn clone_on(
        &self,
        machine: &str,
        repo: (&RepoRef, &RepoBinding, &str),
        spec: &RunnerSpec,
    ) -> CloudResult<()> {
        self.clone_repo(machine, repo, spec, "the merge queue runner")
            .await?;
        self.container_engine_on(machine).await;
        Ok(())
    }

    /// Clone or fetch the repository where `spec` keeps it on `machine`,
    /// for `whom` (as an error names it).
    async fn clone_repo(
        &self,
        machine: &str,
        (original, binding, target): (&RepoRef, &RepoBinding, &str),
        spec: &RunnerSpec,
        whom: &str,
    ) -> CloudResult<()> {
        let dir = spec.repo.display().to_string();
        let rename = refresh_script(&dir, &binding.known_names(original), &binding.canonical)?;
        let clone = clone_script(&binding.canonical.https_url(), &dir, target)?;
        let command = format!("if [ -d '{dir}/.git' ]; then ( {rename} ) || exit 1; fi; {clone}");
        let out = self
            .fleet
            .provider()
            .exec(machine, &command, None, CLONE_TIMEOUT)
            .await?;
        if out.success() {
            return Ok(());
        }
        Err(CloudError::ExecFailed {
            machine: machine.to_string(),
            command: format!("clone the repository for {whom}"),
            exit_code: out.exit_code,
            stderr: out.stderr_summary(400),
        })
    }
}

impl CloudHub {
    /// Make the node on the runner's `machine` a systemd service that
    /// starts at every boot ([`crate::queue_runner::boot`]), so after a
    /// reboot or a wake it starts the runner it kept the spec of without
    /// the hub. Once per start, and idempotent. Best effort: a machine
    /// that can't take it keeps the node's background start, which the
    /// hub starts again when it doesn't answer, so a failure is logged
    /// and the runner goes on.
    async fn start_node_at_boot(&self, machine: &str) {
        let script = install_unit_script();
        let unit = Some(NODE_UNIT.as_bytes().to_vec());
        let out = self
            .fleet
            .provider()
            .exec(machine, &script, unit, UNIT_TIMEOUT)
            .await;
        match out {
            Ok(out) if out.success() => {
                if String::from_utf8_lossy(&out.stdout).contains(NO_SYSTEMD) {
                    tracing::warn!(%machine, "The merge queue runner's machine has no systemd; its node doesn't start at boot");
                } else {
                    tracing::info!(%machine, "The merge queue runner's node starts at boot");
                }
            }
            Ok(out) => {
                tracing::warn!(%machine, stderr = %out.stderr_summary(300), "Could not make the merge queue runner's node start at boot");
            }
            Err(error) => {
                tracing::warn!(%machine, %error, "Could not make the merge queue runner's node start at boot");
            }
        }
    }

    /// Give the runner's machine a container engine, for the throwaway
    /// Postgres of aura-db's live tests (`scripts/queue-postgres.sh`).
    /// Best effort: without one those tests skip with a note, so a
    /// failure here is logged and the runner goes on.
    async fn container_engine_on(&self, machine: &str) {
        let out = self
            .fleet
            .provider()
            .exec(machine, ENGINE_SCRIPT, None, CLONE_TIMEOUT)
            .await;
        match out {
            Ok(out) if out.success() => {}
            Ok(out) => {
                tracing::warn!(%machine, stderr = %out.stderr_summary(300), "No container engine on the merge queue runner; aura-db's live tests skip there");
            }
            Err(error) => {
                tracing::warn!(%machine, %error, "No container engine on the merge queue runner; aura-db's live tests skip there");
            }
        }
    }
}

/// Where the runner on `machine` runs its checks: in its jail unless
/// `config` turns that off (`AURA_QUEUE_JAIL=0`), which is warned of.
fn checks_for(config: &QueueRunnerConfig, machine: &str) -> CheckConfinement {
    if config.jail {
        return CheckConfinement::Jail;
    }
    tracing::warn!(%machine, "AURA_QUEUE_JAIL is off: the merge queue runner's checks run as its node's user, with its GitHub token in reach");
    CheckConfinement::Unconfined
}

/// `work`, failing as a timeout of `op` after `limit`.
async fn within<T>(
    limit: Duration,
    op: &'static str,
    work: impl std::future::Future<Output = CloudResult<T>>,
) -> CloudResult<T> {
    tokio::time::timeout(limit, work)
        .await
        .unwrap_or(Err(CloudError::Timeout { op, after: limit }))
}

/// Puts Docker on a machine that has neither it nor podman, and starts
/// its daemon; once per machine, as its disk keeps it.
pub const ENGINE_SCRIPT: &str = "set -e; \
if command -v docker >/dev/null 2>&1 || command -v podman >/dev/null 2>&1; then exit 0; fi; \
sudo apt-get update -y >/dev/null; \
sudo DEBIAN_FRONTEND=noninteractive apt-get install -y --no-install-recommends docker.io >/dev/null; \
sudo usermod -aG docker \"$(id -un)\" || true; \
(sudo systemctl enable --now docker || sudo service docker start) >/dev/null 2>&1; \
sudo chmod 666 /var/run/docker.sock 2>/dev/null || true; \
docker info >/dev/null";

/// The command that puts a clone of `url` at `dir`: a fetch when it is
/// there already (the runner's disk outlives restarts), else a clone.
/// The clone keeps `target`, the hub's, as its target setting
/// ([`crate::workspace::set_target`]), which the runner's queue follows.
///
/// # Errors
///
/// When `target` is not a safe branch name.
pub fn clone_script(url: &str, dir: &str, target: &str) -> CloudResult<String> {
    let target = crate::workspace::set_target(target)?;
    Ok(format!(
        "set -e; if [ -d '{dir}/.git' ]; then git -C '{dir}' fetch --prune origin; \
         else mkdir -p \"$(dirname '{dir}')\"; git clone '{url}' '{dir}'; fi; \
         cd '{dir}'; {target}"
    ))
}

#[cfg(test)]
mod tests;
