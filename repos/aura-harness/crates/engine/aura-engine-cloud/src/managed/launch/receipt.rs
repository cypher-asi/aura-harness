//! A launch's machine, checked as the old path checks its receipt
//! (`managed/bootstrap.rs`): the requested slot, running at its attested
//! domain, labelled for this agent, owner and install, claimed by a node of
//! the pinned release that speaks this protocol. Only then does the client
//! send the node token to that domain.

use aura_core_protocol::cloud::{NodeClaimed, NODE_PROTOCOL};
use aura_launch::wire::{LaunchView, MachineStatus as LaunchStatus, MachineView, NodeToken};

use super::super::bootstrap::{account_slot, is_slot_domain};
use super::super::{CloudResult, Slot, Status};
use crate::build_cache::{is_build_id, is_sha256};
use crate::machine_env::NODE_PORT;
use crate::names::{LABEL_AGENT, LABEL_OWNER, LABEL_ROLE, ROLE_AGENT};
use crate::provider::{BootstrappedAgent, MachineInfo};
use crate::CloudError;

pub(super) fn validate(
    view: &LaunchView,
    name: &str,
    agent: &str,
    owner: &str,
    install: &str,
    token: &NodeToken,
) -> CloudResult<BootstrappedAgent> {
    let machine = view.machine.as_ref().ok_or_else(unverified)?;
    let claimed = claim(machine)?;
    let labels = &machine.labels;
    let domain = machine.domain.as_deref().unwrap_or_default();
    let labelled = [
        (LABEL_AGENT, agent),
        (LABEL_OWNER, owner),
        (LABEL_ROLE, ROLE_AGENT),
        ("aura.install", install),
    ]
    .iter()
    .all(|&(key, value)| !value.is_empty() && labels.get(key).map(String::as_str) == Some(value));
    let ok = account_slot(name, &machine.name)
        && machine.status == LaunchStatus::Running
        && labelled
        && labels.get("aura.generation").is_some_and(|g| is_sha256(g))
        && labels.get("aura.release").is_some_and(|sha| is_sha256(sha))
        && labels
            .get("aura.recovery")
            .is_none_or(|digest| is_sha256(digest) && is_sha256(agent));
    if !ok {
        return Err(unverified());
    }
    Ok(BootstrappedAgent {
        machine: Slot {
            name: machine.name.clone(),
            domain: domain.to_owned(),
            region: machine.region.clone().unwrap_or_default(),
            labels: labels.clone(),
            status: Status::Running,
        }
        .into(),
        claimed,
        node_token: super::fleet_token(token),
    })
}

/// A renewal or readiness confirmation must be for the exact allocation,
/// even when the provider has recycled a name and domain.
pub(super) fn bound<'a>(
    view: &'a LaunchView,
    expected: &MachineInfo,
) -> CloudResult<&'a MachineView> {
    let machine = view.machine.as_ref().ok_or_else(unverified)?;
    if machine.name != expected.name
        || machine.domain.as_ref() != Some(&expected.domain)
        || ![
            "aura.generation",
            LABEL_AGENT,
            LABEL_OWNER,
            LABEL_ROLE,
            "aura.user",
            "aura.install",
            "aura.managed",
            "aura.build",
            "aura.release",
            "aura.commit",
        ]
        .iter()
        .all(|&key| {
            expected
                .labels
                .get(key)
                .is_some_and(|value| !value.is_empty())
                && machine.labels.get(key) == expected.labels.get(key)
        })
    {
        return Err(unverified());
    }
    Ok(machine)
}

/// A fresh launch and a renewal use the same node receipt checks.
pub(super) fn claim(machine: &MachineView) -> CloudResult<NodeClaimed> {
    let node = machine.node.as_ref().ok_or_else(unverified)?;
    if !is_slot_domain(machine.domain.as_deref().unwrap_or_default(), &machine.name)
        || !is_build_id(&node.build)
        || machine.labels.get("aura.build") != Some(&node.build)
        || node.node_id != machine.name
        || node.port != NODE_PORT
        || node.protocol != NODE_PROTOCOL
    {
        return Err(unverified());
    }
    Ok(NodeClaimed {
        node_id: node.node_id.clone(),
        port: node.port,
        sealed: 0,
        protocol: node.protocol,
        tools: node.tools.clone(),
        build: Some(node.build.clone()),
        features: node.features.clone(),
    })
}

fn unverified() -> CloudError {
    CloudError::UnconfirmedBootstrap("returned an invalid or mismatched launch".into())
}
