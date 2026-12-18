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
    let bad = || unverified(view, name);
    let machine = view.machine.as_ref().ok_or_else(bad)?;
    let node = machine.node.as_ref().ok_or_else(bad)?;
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
        return Err(bad());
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

/// The part of the receipt only the start knows: the machine confirms the
/// plan `model` runs on (`aura.plan`), and names none for a Gateway model
/// or none chosen. The fleet checks it while its start can still cancel
/// the launch, so a machine that does not confirm it is never published.
///
/// # Errors
/// [`CloudError::Auth`] when the label is not the selected plan's.
pub(crate) fn check_plan(machine: &MachineInfo, model: Option<&str>) -> CloudResult<()> {
    let plan = model
        .map(super::super::model::plan_for)
        .transpose()?
        .flatten();
    if machine.labels.get("aura.plan").map(String::as_str) != plan.map(|p| p.id()) {
        return Err(CloudError::Auth(
            "Managed VM did not confirm the selected plan.".into(),
        ));
    }
    Ok(())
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

#[cfg(test)]
mod tests {
    use super::*;

    fn labelled(plan: Option<&str>) -> MachineInfo {
        let labels = plan
            .map(|plan| ("aura.plan".to_owned(), plan.to_owned()))
            .into_iter()
            .collect();
        info("aura-vm-1", "aura-vm-1.boxd.sh", None, labels)
    }

    #[test]
    fn the_machine_must_confirm_exactly_the_selected_plan() {
        for (label, model, ok) in [
            (None, None, true),
            (None, Some("aura-claude-haiku-4-5"), true),
            (Some("claude"), Some("claude/claude-opus-4-7"), true),
            (Some("chatgpt"), Some("chatgpt/gpt-5"), true),
            (None, Some("claude/claude-opus-4-7"), false),
            (Some("chatgpt"), Some("claude/claude-opus-4-7"), false),
            (Some("claude"), Some("aura-claude-haiku-4-5"), false),
            (Some("claude"), None, false),
        ] {
            let checked = check_plan(&labelled(label), model);
            assert_eq!(checked.is_ok(), ok, "{label:?} {model:?}");
            if let Err(error) = checked {
                assert!(matches!(error, CloudError::Auth(why) if why.contains("selected plan")));
            }
        }
    }
}
