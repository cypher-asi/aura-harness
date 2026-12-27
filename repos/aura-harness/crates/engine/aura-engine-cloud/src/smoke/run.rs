//! The smoke check's steps, through the real client driver: list what the
//! account already has, capabilities, launch one new machine to ready,
//! node health, sleep, wake, health again, destroy it, and check it is
//! gone. Stops at the first failure; a failure after the launch destroys
//! that one machine once, and nothing else.

use std::sync::Arc;
use std::time::Instant;

use aura_auth::AuthManager;

use super::guard::{check_account, check_gone, check_new, SmokeError};
use crate::hub::node_client::NodeClient;
use crate::managed::ManagedProvider;
use crate::provider::{MachineInfo, ManagedBootstrap, VmProvider};

/// One step and how long it took.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct StepTime {
    pub step: &'static str,
    pub ms: u128,
}

/// What one run launches, and for whom.
#[derive(Debug, Clone, Copy)]
pub struct Smoke<'a> {
    /// The ZID identity the session must be, when the run pins one.
    pub account: Option<&'a str>,
    /// The throwaway member the machine is for ([`super::throwaway_agent`]).
    pub agent: &'a str,
    /// The `aura.install` label of the machine.
    pub install: &'a str,
}

/// Run the smoke check signed in through `auth`, calling `done` after
/// each step. Machines the account already has are listed, never touched.
///
/// # Errors
/// The first guard or step that failed.
pub async fn run(
    auth: Arc<AuthManager>,
    smoke: Smoke<'_>,
    mut done: impl FnMut(&StepTime),
) -> Result<Vec<StepTime>, SmokeError> {
    check_account(smoke.account, auth.vault().zid_session().as_ref())?;
    let owner = auth.owner();
    let provider = ManagedProvider::new(auth).map_err(|error| step("client", error))?;
    let mut steps = Vec::new();
    let mut time = |name: &'static str, started: Instant| {
        let t = StepTime {
            step: name,
            ms: started.elapsed().as_millis(),
        };
        done(&t);
        steps.push(t);
    };
    let started = Instant::now();
    let before = preflight(&provider).await?;
    time("list and capabilities", started);
    let hash = blake3::hash(format!("aura-owner:{owner}").as_bytes()).to_hex();
    let name = format!("aura-vm-{}", &hash[..32]);
    let tag = crate::names::owner_tag(&owner);
    let started = Instant::now();
    let slot = provider
        .launch(
            &name,
            smoke.agent,
            &tag,
            smoke.install,
            None,
            &crate::BootReporter::none(),
        )
        .await
        .map_err(|error| step("launch", error))?;
    let machine = slot.machine.clone();
    check_new(&before, &machine.name)?;
    time("launch", started);
    let node = NodeClient::new(
        machine.name.clone(),
        machine.url().to_string(),
        slot.node_token,
    );
    if let Err(failure) = lifecycle(&provider, &machine, &node, &mut time).await {
        return Err(clean_up(&provider, &machine.name, failure).await);
    }
    let started = Instant::now();
    check_gone(&names(&provider).await?, &machine.name)?;
    time("gone", started);
    Ok(steps)
}

async fn preflight(provider: &ManagedProvider) -> Result<Vec<String>, SmokeError> {
    let before = names(provider).await?;
    if !provider
        .uses_launches()
        .await
        .map_err(|error| step("capabilities", error))?
    {
        return Err(SmokeError::NoLaunches);
    }
    Ok(before)
}

/// Ready, health, sleep, wake, health, destroy.
async fn lifecycle(
    provider: &ManagedProvider,
    machine: &MachineInfo,
    node: &NodeClient,
    time: &mut impl FnMut(&'static str, Instant),
) -> Result<(), Lifecycle> {
    let started = Instant::now();
    ManagedBootstrap::ready(provider, machine)
        .await
        .map_err(|e| Lifecycle::Before(step("ready", e)))?;
    healthy(node, "probe").await.map_err(Lifecycle::Before)?;
    time("ready and probe", started);
    let started = Instant::now();
    VmProvider::hibernate(provider, &machine.name)
        .await
        .map_err(|e| Lifecycle::Before(step("sleep", e)))?;
    time("sleep", started);
    let started = Instant::now();
    VmProvider::wake(provider, &machine.name)
        .await
        .map_err(|e| Lifecycle::Before(step("wake", e)))?;
    healthy(node, "probe after wake")
        .await
        .map_err(Lifecycle::Before)?;
    time("wake and probe", started);
    let started = Instant::now();
    VmProvider::destroy(provider, &machine.name)
        .await
        .map_err(|e| Lifecycle::Destroy(step("destroy", e)))?;
    time("destroy", started);
    Ok(())
}

/// Where the lifecycle stopped: before the destroy, which leaves a
/// machine to clean up, or at the destroy itself, which is not retried.
enum Lifecycle {
    Before(SmokeError),
    Destroy(SmokeError),
}

/// Destroy the smoke check's own `machine` once after `failure`, and say
/// whether it went. A failed destroy is not retried.
async fn clean_up(provider: &ManagedProvider, machine: &str, failure: Lifecycle) -> SmokeError {
    let (failure, cleaned) = match failure {
        Lifecycle::Before(failure) => {
            let cleaned = VmProvider::destroy(provider, machine).await.is_ok();
            (failure, cleaned)
        }
        Lifecycle::Destroy(failure) => (failure, false),
    };
    SmokeError::AfterLaunch {
        machine: machine.to_owned(),
        failure: Box::new(failure),
        cleaned,
    }
}

async fn healthy(node: &NodeClient, name: &'static str) -> Result<(), SmokeError> {
    if node.healthy().await {
        Ok(())
    } else {
        Err(SmokeError::Check {
            step: name,
            what: "the node did not answer /health".into(),
        })
    }
}

async fn names(provider: &ManagedProvider) -> Result<Vec<String>, SmokeError> {
    let machines = VmProvider::list(provider, &[])
        .await
        .map_err(|e| step("list", e))?;
    Ok(machines.into_iter().map(|m| m.name).collect())
}

fn step(step: &'static str, error: crate::CloudError) -> SmokeError {
    SmokeError::Step { step, error }
}
