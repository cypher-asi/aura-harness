//! A launch's machine, checked before it is used: the requested slot, running at its attested
//! domain, labelled for this agent, owner and install, claimed by a node of
//! the pinned release that speaks this protocol. Only then does the client
//! send the node token to that domain.

use std::collections::BTreeMap;

use aura_core_protocol::cloud::{NodeClaimed, NODE_PROTOCOL};
use aura_launch::wire::messages::{self, ClaimField};
use aura_launch::wire::{Ident, LaunchView, MachineStatus as LaunchStatus, NodeToken};

use super::super::bootstrap::{account_slot, is_slot_domain};
use super::super::CloudResult;
use crate::build_cache::{is_build_id, is_sha256};
use crate::machine_env::NODE_PORT;
use crate::names::{LABEL_AGENT, LABEL_OWNER, LABEL_ROLE, ROLE_AGENT};
use crate::provider::{BootstrappedAgent, MachineInfo, MachineStatus};
use crate::CloudError;

pub(super) fn validate(
    view: &LaunchView,
    name: &str,
    agent: &str,
    owner: &str,
    install: &str,
    token: &NodeToken,
) -> CloudResult<BootstrappedAgent> {
    let machine = view
        .machine
        .as_ref()
        .ok_or_else(|| unverified(view, name))?;
    let node = machine
        .node
        .as_ref()
        .ok_or_else(|| unverified(view, name))?;
    let labels = &machine.labels;
    let domain = machine.domain.as_deref().unwrap_or_default();
    let labelled = [
        (LABEL_AGENT, agent),
        (LABEL_OWNER, owner),
        (LABEL_ROLE, ROLE_AGENT),
        ("aura.install", install),
        ("aura.build", node.build.as_str()),
    ]
    .iter()
    .all(|&(key, value)| !value.is_empty() && labels.get(key).map(String::as_str) == Some(value));
    let ok = account_slot(name, &machine.name)
        && machine.status == LaunchStatus::Running
        && is_slot_domain(domain, &machine.name)
        && labelled
        && labels.get("aura.generation").is_some_and(|g| is_sha256(g))
        && labels.get("aura.release").is_some_and(|sha| is_sha256(sha))
        && labels
            .get("aura.recovery")
            .is_none_or(|digest| is_sha256(digest) && is_sha256(agent))
        && is_build_id(&node.build)
        && node.node_id == machine.name
        && node.port == NODE_PORT
        && node.protocol == NODE_PROTOCOL;
    if !ok {
        return Err(unverified(view, name));
    }
    Ok(BootstrappedAgent {
        machine: info(
            &machine.name,
            domain,
            machine.region.as_deref(),
            labels.clone(),
        ),
        claimed: NodeClaimed {
            node_id: node.node_id.clone(),
            port: node.port,
            sealed: 0,
            protocol: node.protocol,
            tools: node.tools.clone(),
            build: Some(node.build.clone()),
            features: node.features.clone(),
        },
        node_token: super::fleet_token(token),
    })
}

fn info(
    name: &str,
    domain: &str,
    region: Option<&str>,
    labels: BTreeMap<String, String>,
) -> MachineInfo {
    MachineInfo {
        id: name.to_owned(),
        name: name.to_owned(),
        status: MachineStatus::Running,
        region: region.unwrap_or_default().to_owned(),
        vcpu: 2,
        memory_bytes: 8 << 30,
        disk_bytes: crate::provider::MACHINE_DISK_BYTES,
        domain: domain.to_owned(),
        public_ip: String::new(),
        ssh_port: 0,
        isolated: true,
        shared: false,
        labels,
        source: None,
        created_ms: 0,
        boot_ms: 0,
        last_connected_ms: 0,
    }
}

/// A ready launch whose machine is not the one asked for. The machine may
/// still run, so it is never retried automatically: support reconciles it.
fn unverified(view: &LaunchView, name: &str) -> CloudError {
    let vm = view.machine.as_ref().map_or(name, |machine| &machine.name);
    let failure = messages::claim_rejected(&Ident::parse_or(vm, "unknown"), ClaimField::Receipt)
        .for_launch(view.id)
        .with_cleanup(view.cleanup.clone());
    CloudError::Launch(Box::new(failure))
}
