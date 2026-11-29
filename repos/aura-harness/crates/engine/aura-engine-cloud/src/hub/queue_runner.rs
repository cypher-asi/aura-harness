//! Starting the merge queue's cloud runner from the hub
//! (`docs/merge-queue-runner.md` §3): its machine at the size the org's
//! quota allows, the hub's aura build on it, a claim keyed by the
//! machine's name, the repository cloned there, and the runner started.
//!
//! The machine starts from the base snapshot (toolchain, `gh`, the node),
//! which is captured at one size, so a new runner is resized to its own
//! after it comes up. The repository's GitHub token reaches it only as its
//! boxd secret, as for agent machines.

use std::collections::BTreeMap;
use std::time::Duration;

use aura_config::{MachineSize, QueueRunnerConfig};
use aura_exec_merge_queue::runner::{RunnerApi, RunnerSpec};

use super::node_client::NodeClient;
use super::CloudHub;
use crate::boot::{BootReporter, BootStage};
use crate::error::{CloudError, CloudResult};
use crate::github::RepoRef;
use crate::machine_up::await_up;
use crate::provider::{MachineInfo, MachineOrigin};
use crate::queue_runner::{choose_size, ensure_runner, runner_spec, Provisioned, RunnerPlan};

/// Longest the runner's first clone may take.
const CLONE_TIMEOUT: Duration = Duration::from_secs(20 * 60);

/// A runner the hub started.
#[derive(Debug, Clone)]
pub struct StartedRunner {
    /// Its machine
    pub machine: MachineInfo,
    /// Its node, as the hub calls it
    pub client: NodeClient,
    /// What it runs
    pub spec: RunnerSpec,
    /// The size it was asked for
    pub size: MachineSize,
}

impl CloudHub {
    /// Start `repo`'s merge queue runner as `config` says: find, wake or
    /// make its machine, claim it, clone the repository on it and start
    /// the runner. `target` is the branch it lands on.
    ///
    /// # Errors
    ///
    /// The runner is off, or a step fails: boxd, the claim, the clone or
    /// the runner's start. The hub then keeps the queue.
    pub async fn start_queue_runner(
        &self,
        repo: &RepoRef,
        target: &str,
        config: &QueueRunnerConfig,
        boot: &BootReporter,
    ) -> CloudResult<StartedRunner> {
        let base = self.snapshots.ensure_base_reported(boot).await?;
        let repos = self.repo_sync();
        let status = repos.ensure(repo).await?;
        let identity = repos.identity().await;
        let plan = self
            .runner_plan(repo, config, &base.name, &status.secret)
            .await;
        let size = plan.size;
        let machine = self
            .runner_machine(&plan, base.aura_build.as_deref(), boot)
            .await?;
        let git = Self::git_claim(
            Some(target),
            Some(repo),
            Some(status.secret),
            identity.as_ref(),
        );
        let (_, token) = self.fleet.claim_machine(&machine, git).await?;
        let spec = runner_spec(&machine.name, &repo.full_name());
        self.clone_on(&machine.name, &repo.https_url(), &spec)
            .await?;
        let client = NodeClient::new(machine.name.clone(), machine.url(), token);
        client
            .start(&spec)
            .await
            .map_err(|e| CloudError::InvalidResponse {
                op: "queue runner start",
                message: e.to_string(),
            })?;
        tracing::info!(machine = %machine.name, %size, "The merge queue runner is up");
        Ok(StartedRunner {
            machine,
            client,
            spec,
            size,
        })
    }

    /// The runner's machine as `plan` says, up and at its size: woken or
    /// made, and when made, given the hub's build if the snapshot's
    /// (`made_with`) is older.
    async fn runner_machine(
        &self,
        plan: &RunnerPlan,
        made_with: Option<&str>,
        boot: &BootReporter,
    ) -> CloudResult<MachineInfo> {
        let provider = self.fleet.provider();
        let (machine, fresh) = match ensure_runner(provider.as_ref(), plan).await? {
            Provisioned::Disabled => {
                return Err(CloudError::InvalidResponse {
                    op: "queue runner",
                    message: "AURA_QUEUE_RUNNER is off".to_string(),
                })
            }
            Provisioned::Created(machine) => (machine, true),
            Provisioned::Woken(machine) | Provisioned::Running(machine) => (machine, false),
        };
        await_up(provider.as_ref(), &machine.name, BootStage::Create, boot).await?;
        let machine = self.sized(machine, plan.size, boot).await?;
        if fresh {
            if let Some(binary) = self.build_to_install(made_with).await {
                self.fleet
                    .install_before_claim(&machine.name, &binary, boot)
                    .await?;
            }
        }
        Ok(machine)
    }

    /// The plan of `repo`'s runner: the size the org's quota allows, the
    /// base snapshot `base`, and the repository's token `secret`.
    async fn runner_plan(
        &self,
        repo: &RepoRef,
        config: &QueueRunnerConfig,
        base: &str,
        secret: &str,
    ) -> RunnerPlan {
        let offer = self
            .fleet
            .provider()
            .machine_sizes()
            .await
            .unwrap_or_default();
        RunnerPlan {
            config: *config,
            size: choose_size(&offer, config),
            install: self.placements.lock().install.clone(),
            repo: repo.full_name(),
            origin: MachineOrigin::Snapshot(base.to_string()),
            secrets: vec![secret.to_string()],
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
    async fn clone_on(&self, machine: &str, url: &str, spec: &RunnerSpec) -> CloudResult<()> {
        let command = clone_script(url, &spec.repo.display().to_string());
        let out = self
            .fleet
            .provider()
            .exec(machine, &command, None, CLONE_TIMEOUT)
            .await?;
        if out.success() {
            self.container_engine_on(machine).await;
            return Ok(());
        }
        Err(CloudError::ExecFailed {
            machine: machine.to_string(),
            command: "clone the repository for the merge queue runner".to_string(),
            exit_code: out.exit_code,
            stderr: out.stderr_summary(400),
        })
    }
}

impl CloudHub {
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
#[must_use]
pub fn clone_script(url: &str, dir: &str) -> String {
    format!(
        "set -e; if [ -d '{dir}/.git' ]; then git -C '{dir}' fetch --prune origin; \
         else mkdir -p \"$(dirname '{dir}')\"; git clone '{url}' '{dir}'; fi"
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_machine_with_an_engine_installs_none() {
        assert!(ENGINE_SCRIPT.starts_with(
            "set -e; if command -v docker >/dev/null 2>&1 || command -v podman >/dev/null 2>&1; then exit 0; fi;"
        ));
        assert!(ENGINE_SCRIPT.contains("docker.io"));
    }

    #[test]
    fn the_runner_clone_is_fetched_when_it_is_there() {
        let script = clone_script(
            "https://github.com/o/r.git",
            "/home/boxd/aura-queue/ab/repo",
        );
        assert!(script.contains("if [ -d '/home/boxd/aura-queue/ab/repo/.git' ]"));
        assert!(script.contains("fetch --prune origin"));
        assert!(script
            .contains("git clone 'https://github.com/o/r.git' '/home/boxd/aura-queue/ab/repo'"));
    }
}
