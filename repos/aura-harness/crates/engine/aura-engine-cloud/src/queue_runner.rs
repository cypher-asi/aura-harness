//! The merge queue's cloud runner machine (`docs/merge-queue-runner.md`
//! §3, §8): one boxd machine per repository, made only when the user
//! turned the runner on ([`QueueRunnerConfig::enabled`]), and the idle
//! policy and price it runs at.
//!
//! ## Invariants
//!
//! - Nothing is created, woken or changed while the runner is off.
//! - A repository has at most one runner machine, found by its labels
//!   ([`LABEL_ROLE`] = [`ROLE_QUEUE_RUNNER`], [`LABEL_REPO`] = its tag),
//!   so the agents' orphan sweep, which only takes `agent` machines,
//!   never removes it.
//! - The repository's GitHub tokens reach the machine only as the boxd
//!   secrets named in [`RunnerPlan::secrets`] (`bxds_` placeholders on
//!   the machine): the runner's own, the only one with `workflows` write
//!   ([`crate::names::repo_land_secret`]), then the members', which only
//!   an older runner node falls back to. A runner found running or asleep
//!   is given them again, best effort.

use std::collections::BTreeMap;

use aura_config::{MachineSize, QueueRunnerConfig, RunnerIdle};
use aura_core_types::PriceRates;
use aura_exec_merge_queue::runner::RunnerSpec;

use crate::error::CloudResult;
use crate::names::{repo_tag, LABEL_INSTALL, LABEL_ROLE};
use crate::provider::{MachineInfo, MachineOrigin, MachineStatus, NewMachine, VmProvider};

/// [`LABEL_ROLE`] of queue runner machines.
pub const ROLE_QUEUE_RUNNER: &str = "queue-runner";
/// Label naming the repository a runner lands for, by its tag.
pub const LABEL_REPO: &str = "aura.repo";
/// Where the runner's clone and work folder live on its machine's disk.
pub const RUNNER_HOME: &str = "/home/boxd/aura-queue";
/// Memory a busy runner has in use: a workspace `cargo test` at full
/// parallelism, about half an `8x32` machine.
const BUSY_MEMORY_SHARE: f64 = 0.5;
/// Memory an idle, awake runner has in use (the node and page cache).
const IDLE_MEMORY_GIB: f64 = 3.0;
/// vCPU an idle, awake runner keeps busy.
const IDLE_VCPU: f64 = 0.1;
/// Disk a runner keeps written: its clone and its build cache.
const DISK_GIB: f64 = 60.0;
/// Hours in an average month.
const MONTH_HOURS: f64 = 730.0;

/// What the hub needs to make a repository's runner machine.
#[derive(Debug, Clone, PartialEq)]
pub struct RunnerPlan {
    /// The runner's settings
    pub config: QueueRunnerConfig,
    /// Its machine's size ([`choose_size`])
    pub size: MachineSize,
    /// This install's id, labelled on every machine it makes
    pub install: String,
    /// The repository, `owner/name`
    pub repo: String,
    /// What the machine boots from: the project's snapshot
    pub origin: MachineOrigin,
    /// The boxd secrets it gets: the runner's GitHub token
    /// ([`crate::names::repo_land_secret`]), then the members'
    pub secrets: Vec<String>,
    /// Its environment (an allowlist, as for agent machines)
    pub env: BTreeMap<String, String>,
}

/// What [`ensure_runner`] did.
#[derive(Debug, Clone, PartialEq)]
pub enum Provisioned {
    /// The runner is off: nothing was done
    Disabled,
    /// A machine was made
    Created(MachineInfo),
    /// The repository's machine was asleep and was woken
    Woken(MachineInfo),
    /// The repository's machine was running already
    Running(MachineInfo),
}

/// The runner's size: the one the config names, else the largest `offer`
/// (the org's boxd quota) allows. A named size the quota doesn't allow is
/// kept, and logged: boxd refuses or shrinks it, and says so. Either is
/// logged with the org's ceiling, so a runner smaller than the quota
/// allows shows why.
#[must_use]
pub fn choose_size(offer: &crate::sizes::SizeOffer, config: &QueueRunnerConfig) -> MachineSize {
    match config.size {
        Some(size) => {
            if offer.allows(size) {
                tracing::info!(%size, ceiling = %offer.ceiling, "The merge queue runner takes the size AURA_QUEUE_RUNNER_SIZE names");
            } else {
                tracing::warn!(%size, ceiling = %offer.ceiling, "The merge queue runner's size is above the org's quota");
            }
            size
        }
        None => {
            let size = offer.largest();
            tracing::info!(%size, ceiling = %offer.ceiling, "The merge queue runner takes the largest size the org's quota allows");
            size
        }
    }
}

/// The sizes the org may ask boxd for; the platform's when boxd can't
/// say, logged, as a runner is then smaller than the org's quota may allow.
pub async fn size_offer(provider: &dyn VmProvider) -> crate::sizes::SizeOffer {
    match provider.machine_sizes().await {
        Ok(offer) => offer,
        Err(error) => {
            let ceiling = crate::sizes::PLATFORM_CEILING;
            tracing::warn!(%error, %ceiling, "Could not read the org's machine size ceiling from boxd; the merge queue runner is sized under the platform's");
            crate::sizes::SizeOffer::default()
        }
    }
}

/// The name of `repo`'s runner machine: `aura-queue-<repo tag>`.
#[must_use]
pub fn runner_name(repo: &str) -> String {
    format!("aura-queue-{}", repo_tag(repo))
}

/// Make sure `plan.repo` has a runner machine awake, when the runner is
/// on: find it by its labels, wake it if it sleeps, else make it; then
/// set its idle policy. Its bot check is turned off each time, found
/// running or not: while it is on, boxd's proxy answers the hub's calls
/// to the node with a challenge page (a 503).
///
/// # Errors
/// boxd refused or couldn't be reached.
pub async fn ensure_runner(
    provider: &dyn VmProvider,
    plan: &RunnerPlan,
) -> CloudResult<Provisioned> {
    if !plan.config.enabled {
        return Ok(Provisioned::Disabled);
    }
    let selector = [
        format!("{LABEL_ROLE}={ROLE_QUEUE_RUNNER}"),
        format!("{LABEL_REPO}={}", repo_tag(&plan.repo)),
    ];
    let found = provider.list(&selector).await?.into_iter().next();
    let provisioned = match found {
        Some(machine) if is_asleep(&machine.status) => {
            provider.wake(&machine.name).await?;
            attach_secrets(provider, &machine.name, plan).await;
            Provisioned::Woken(machine)
        }
        Some(machine) => {
            attach_secrets(provider, &machine.name, plan).await;
            Provisioned::Running(machine)
        }
        None => {
            let created = provider.create(&new_machine(plan), &plan.origin).await?;
            tracing::info!(machine = %created.name, size = %plan.size, "Created the merge queue runner");
            Provisioned::Created(created)
        }
    };
    if let Provisioned::Created(machine) | Provisioned::Woken(machine) = &provisioned {
        apply_idle(provider, &machine.name, &plan.config).await?;
    }
    if let Provisioned::Created(machine)
    | Provisioned::Woken(machine)
    | Provisioned::Running(machine) = &provisioned
    {
        provider.set_bot_protection(&machine.name, false).await?;
    }
    Ok(provisioned)
}

pub(crate) fn is_asleep(status: &MachineStatus) -> bool {
    matches!(
        status,
        MachineStatus::Standby | MachineStatus::Hibernated | MachineStatus::Stopped
    )
}

/// Make the found runner `machine` list `plan`'s secrets: one made before
/// the runner had a token of its own listed only the members'. Best
/// effort: a failure is logged and the start goes on.
async fn attach_secrets(provider: &dyn VmProvider, machine: &str, plan: &RunnerPlan) {
    if plan.secrets.is_empty() {
        return;
    }
    if let Err(error) = provider.attach_secrets(machine, &plan.secrets).await {
        tracing::warn!(%machine, %error, "Could not give the merge queue runner its GitHub secrets");
    }
}

fn new_machine(plan: &RunnerPlan) -> NewMachine {
    let mut machine = NewMachine::named(runner_name(&plan.repo));
    machine.size = plan.size;
    machine.labels = BTreeMap::from([
        (LABEL_INSTALL.to_string(), plan.install.clone()),
        (LABEL_ROLE.to_string(), ROLE_QUEUE_RUNNER.to_string()),
        (LABEL_REPO.to_string(), repo_tag(&plan.repo)),
    ]);
    machine.env.clone_from(&plan.env);
    machine.secrets.clone_from(&plan.secrets);
    machine
}

/// Set boxd's idle clock on `machine` as `config` says. Its own outbound
/// connections (fetches, pushes, GitHub calls) don't count as activity,
/// so a runner with nothing queued does go to sleep.
///
/// # Errors
/// boxd refused or couldn't be reached.
pub async fn apply_idle(
    provider: &dyn VmProvider,
    machine: &str,
    config: &QueueRunnerConfig,
) -> CloudResult<()> {
    let secs = u32::try_from(config.idle_secs).unwrap_or(u32::MAX);
    let (hibernate, suspend) = match config.idle {
        RunnerIdle::Hibernate => (secs, 0),
        RunnerIdle::Suspend => (0, secs),
        RunnerIdle::Awake => (0, 0),
    };
    provider.set_auto_hibernate(machine, hibernate).await?;
    provider.set_auto_suspend(machine, suspend).await?;
    provider.set_idle_ignore_outbound(machine, true).await
}

/// What the hub asks the runner on `machine` to run for `repo`.
#[must_use]
pub fn runner_spec(machine: &str, repo: &str) -> RunnerSpec {
    let folder = format!("{RUNNER_HOME}/{}", repo_tag(repo));
    RunnerSpec {
        repository_id: None,
        repo: format!("{folder}/repo").into(),
        work: format!("{folder}/work").into(),
        remote: "origin".to_string(),
        owner: format!("runner:{machine}"),
        checks: aura_exec_merge_queue::runner::CheckConfinement::Jail,
    }
}

/// What a runner of `size` costs per hour at `rates`, in each state,
/// for the user to approve before turning it on.
#[derive(Debug, Clone, PartialEq)]
pub struct RunnerCost {
    /// Testing: every vCPU busy, half the memory in use
    pub busy: f64,
    /// Awake with nothing to do
    pub idle_awake: f64,
    /// Hibernated or on standby with memory released: disk only
    pub asleep: f64,
    /// A month awake and idle
    pub idle_month: f64,
    /// A month asleep
    pub asleep_month: f64,
    /// Currency of every figure
    pub currency: String,
}

/// The estimate of [`RunnerCost`] for a runner of `size`.
#[must_use]
pub fn runner_cost(size: MachineSize, rates: &PriceRates) -> RunnerCost {
    let vcpu = f64::from(size.vcpu());
    let memory = f64::from(size.memory_gib());
    let disk = DISK_GIB * rates.disk_gib_hour;
    let busy = vcpu * rates.vcpu_hour + memory * BUSY_MEMORY_SHARE * rates.mem_gib_hour + disk;
    let idle_awake = IDLE_VCPU * rates.vcpu_hour + IDLE_MEMORY_GIB * rates.mem_gib_hour + disk;
    RunnerCost {
        busy,
        idle_awake,
        asleep: disk,
        idle_month: idle_awake * MONTH_HOURS,
        asleep_month: disk * MONTH_HOURS,
        currency: rates.currency.clone(),
    }
}

pub mod bench;
pub mod boot;
pub mod status;
#[cfg(test)]
mod tests;
