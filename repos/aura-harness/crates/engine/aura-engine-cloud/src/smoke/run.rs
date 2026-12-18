//! The smoke check's steps, through the real client driver: capabilities,
//! launch to ready, node health, sleep, wake, health again, destroy, and
//! an empty account at the end. Stops at the first failure.

use std::sync::Arc;
use std::time::Instant;

use aura_auth::AuthManager;

use super::guard::{check_account, check_empty, SmokeError};
use crate::hub::node_client::NodeClient;
use crate::managed::ManagedProvider;
use crate::provider::{ManagedBootstrap, VmProvider};

/// One step and how long it took.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct StepTime {
    pub step: &'static str,
    pub ms: u128,
}

/// The throwaway agent the smoke check launches.
const AGENT: &str = "5e0ce5e0ce5e0ce5e0ce5e0ce5e0ce5e0ce5e0ce5e0ce5e0ce5e0ce5e0ce5e0c";

/// Run the smoke check for the fixture `account`, signed in through
/// `auth`, calling `done` after each step.
///
/// # Errors
/// The first guard or step that failed.
pub async fn run(
    auth: Arc<AuthManager>,
    account: &str,
    install: &str,
    mut done: impl FnMut(&StepTime),
) -> Result<Vec<StepTime>, SmokeError> {
    check_account(account, auth.vault().zid_session().as_ref())?;
    let owner = auth.owner();
    let provider = ManagedProvider::new(auth).map_err(|error| step("client", error))?;
    let mut steps = Vec::new();
    let mut time = |name: &'static str, started: Instant, steps: &mut Vec<StepTime>| {
        let t = StepTime {
            step: name,
            ms: started.elapsed().as_millis(),
        };
        done(&t);
        steps.push(t);
    };
    let started = Instant::now();
    let listed = names(&provider).await?;
    check_empty(&listed)?;
    require_launches(&provider).await?;
    time("guards", started, &mut steps);
    let hash = blake3::hash(format!("aura-owner:{owner}").as_bytes()).to_hex();
    let name = format!("aura-vm-{}", &hash[..32]);
    let tag = crate::names::owner_tag(&owner);
    let started = Instant::now();
    let slot = provider
        .launch(&name, AGENT, &tag, install, None)
        .await
        .map_err(|error| step("launch", error))?;
    let machine = slot.machine.clone();
    time("launch", started, &mut steps);
    let node = NodeClient::new(
        machine.name.clone(),
        machine.url().to_string(),
        slot.node_token,
    );
    lifecycle(&provider, &machine, &node, &mut |n, s| {
        time(n, s, &mut steps);
    })
    .await?;
    let started = Instant::now();
    check_empty(&names(&provider).await?).map_err(|e| SmokeError::Check {
        step: "after destroy",
        what: e.to_string(),
    })?;
    time("empty", started, &mut steps);
    Ok(steps)
}

/// Ready, health, sleep, wake, health, destroy.
async fn lifecycle(
    provider: &ManagedProvider,
    machine: &crate::provider::MachineInfo,
    node: &NodeClient,
    time: &mut impl FnMut(&'static str, Instant),
) -> Result<(), SmokeError> {
    let started = Instant::now();
    // No workspace is seeded here: the machine's release commit stands in.
    let commit = machine
        .labels
        .get("aura.commit")
        .map_or("", String::as_str);
    ManagedBootstrap::ready(provider, machine, commit)
        .await
        .map_err(|e| step("ready", e))?;
    healthy(node, "probe").await?;
    time("ready and probe", started);
    let started = Instant::now();
    VmProvider::hibernate(provider, &machine.name)
        .await
        .map_err(|e| step("sleep", e))?;
    time("sleep", started);
    let started = Instant::now();
    VmProvider::wake(provider, &machine.name)
        .await
        .map_err(|e| step("wake", e))?;
    healthy(node, "probe after wake").await?;
    time("wake and probe", started);
    let started = Instant::now();
    VmProvider::destroy(provider, &machine.name)
        .await
        .map_err(|e| step("destroy", e))?;
    time("destroy", started);
    Ok(())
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

/// The API must serve launch protocol 1; an API that did not answer is a
/// failed step, not a guard refusal.
async fn require_launches(provider: &ManagedProvider) -> Result<(), SmokeError> {
    provider
        .require_launches()
        .await
        .map_err(|error| match error {
            crate::CloudError::Launch(failure)
                if failure.code == aura_launch::wire::Code::ServiceNotReady =>
            {
                SmokeError::NoLaunches
            }
            error => step("capabilities", error),
        })
}
