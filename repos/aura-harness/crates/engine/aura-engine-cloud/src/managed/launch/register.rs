//! The register phase (`docs/cloud-boot/phases.md`, 10): a launched
//! machine becomes its agent's fleet entry.
//!
//! # Invariants
//!
//! - Keyed by agent. An entry already recorded for the same instance (its
//!   id, name and generation) is reused as it is; an entry for any other
//!   machine is a `HUB_STATE_CONFLICT`, and nothing changes.
//! - The fleet stays the only writer of entries and ledger rows
//!   ([`crate::fleet::VmFleet::register_launched`]); this module owns only
//!   the rule of what it may write.

use aura_launch::wire::{messages, Ident, LaunchFailure};

use super::super::bootstrap::GENERATION;
use crate::provider::MachineInfo;

/// Whether `launched` may stand for `agent`, whose entry records
/// `recorded`: only when it is the same instance.
///
/// # Errors
/// `HUB_STATE_CONFLICT` (phase register, contact support) for another one.
pub(crate) fn admit(
    agent: &str,
    recorded: &MachineInfo,
    launched: &MachineInfo,
) -> Result<(), LaunchFailure> {
    let same = recorded.id == launched.id
        && recorded.name == launched.name
        && recorded.labels.get(GENERATION) == launched.labels.get(GENERATION);
    if same {
        return Ok(());
    }
    Err(messages::hub_state_conflict(
        &Ident::parse_or(agent, "member"),
        &Ident::parse_or(&recorded.name, "recorded"),
        &Ident::parse_or(&launched.name, "launched"),
    ))
}

#[cfg(test)]
mod tests {
    use super::*;
    use aura_launch::wire::{Code, Next, Phase};

    fn machine(id: &str, name: &str, generation: &str) -> MachineInfo {
        MachineInfo {
            id: id.into(),
            name: name.into(),
            status: crate::MachineStatus::Running,
            region: String::new(),
            vcpu: 2,
            memory_bytes: 0,
            disk_bytes: 0,
            domain: format!("{name}.boxd.sh"),
            public_ip: String::new(),
            ssh_port: 0,
            isolated: true,
            shared: false,
            labels: [(GENERATION.to_owned(), generation.to_owned())].into(),
            source: None,
            created_ms: 0,
            boot_ms: 0,
            last_connected_ms: 0,
        }
    }

    #[test]
    fn only_the_same_instance_and_generation_is_admitted() {
        let launched = machine("vm-1", "aura-vm-a", "g1");
        assert!(admit("agent", &launched.clone(), &launched).is_ok());
        for recorded in [
            machine("vm-2", "aura-vm-a", "g1"),
            machine("vm-1", "aura-vm-b", "g1"),
            machine("vm-1", "aura-vm-a", "g0"),
        ] {
            let failure = admit("agent", &recorded, &launched).unwrap_err();
            assert_eq!(failure.code, Code::HubStateConflict);
            assert_eq!(failure.phase, Phase::Register);
            assert_eq!(failure.next, Next::ContactSupport);
            assert!(
                failure.message.contains(&recorded.name),
                "{}",
                failure.message
            );
        }
    }
}
