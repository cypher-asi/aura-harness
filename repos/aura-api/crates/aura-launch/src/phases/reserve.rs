//! Phase 3, reserve: pick a free slot and record the launch with its
//! `account_vms` row, in one transaction.
//!
//! Slot rule: candidates are ordinal 0, then each granted ordinal. An
//! ordinal is free only when it has no reservation and the provider has no
//! machine of its name. A provider machine without a reservation occupies
//! its ordinal, is reported and is never adopted (RUS1001's rule, for every
//! ordinal). A member with a reservation gets no second one.

use super::authorize::Caller;
use super::run::Failed;
use super::{timed, Env};
use crate::provider::VmStatus;
use crate::record::{numbered, Body, Launch, Release, Secured};
use crate::store::{Reserved, Slot};
use crate::wire::messages::{self, MachineState, Occupant, Occupier, ProviderOp};
use crate::wire::{Ident, LaunchState, Phase, StartRequest};

/// Seconds each read of a candidate's name may take.
const CALL_SECS: u32 = 5;

/// The launch recorded for `start`, or why there is no slot for it.
pub(crate) async fn reserve(
    env: Env<'_>,
    caller: &Caller,
    start: &StartRequest,
    release: Release,
) -> Result<Launch, Failed> {
    let slots = env.store.slots().await?;
    if let Some(slot) = slots
        .iter()
        .find(|s| s.member.as_deref() == Some(start.agent.as_str()))
    {
        let state = machine_state(env, &slot.machine).await;
        let vm = Ident::parse_or(&slot.machine, "this-machine");
        return Err(messages::member_already_placed(None, &vm, state).into());
    }
    for slot in slots.iter().filter(|s| s.member.is_none()) {
        legacy_member(env, slot, &start.agent).await?;
    }
    let grants = env.store.grants().await?;
    let mut occupied = Vec::new();
    for ordinal in candidates(&grants) {
        let name = numbered(&caller.machine_base, ordinal);
        let vm = Ident::parse_or(&name, "this-machine");
        if let Some(slot) = slots.iter().find(|s| s.ordinal == ordinal) {
            occupied.push(occupant(env, slot, vm).await);
            continue;
        }
        match timed(ProviderOp::GetVm, CALL_SECS, env.provider.get(&name)).await {
            Ok(None) => return record(env, caller, start, release, ordinal, name).await,
            Ok(Some(_)) => occupied.push(Occupant {
                ordinal: u32::from(ordinal),
                vm,
                by: Occupier::ProviderOnly,
            }),
            Err(error) => return Err(super::provider_failure(Phase::Reserve, error, &vm).into()),
        }
    }
    Err(messages::capacity_exhausted(&occupied, !grants.is_empty()).into())
}

/// A legacy row records no member: its machine's `aura.agent` label says
/// whose it is, read only and never adopted. The requesting member's own
/// legacy machine is "already placed"; one whose owner cannot be read
/// blocks every slot, as a second machine for its member must not be made
/// (RUS1001's rule).
async fn legacy_member(env: Env<'_>, slot: &Slot, agent: &str) -> Result<(), Failed> {
    let vm = Ident::parse_or(&slot.machine, "this-machine");
    let found = timed(
        ProviderOp::GetVm,
        CALL_SECS,
        env.provider.get(&slot.machine),
    )
    .await;
    let owner = match &found {
        // Gone at boxd: the row still holds its slot, but no member.
        Ok(None) => return Ok(()),
        Ok(Some(machine)) => machine.labels.get("aura.agent").filter(|a| is_member(a)),
        Err(_) => None,
    };
    match owner {
        Some(owner) if owner == agent => {
            let state = machine_state(env, &slot.machine).await;
            Err(messages::member_already_placed(None, &vm, state).into())
        }
        Some(_) => Ok(()),
        None => {
            let occupant = Occupant {
                ordinal: u32::from(slot.ordinal),
                vm,
                by: Occupier::Unassigned {
                    state: MachineState::Unknown,
                },
            };
            let mut failure = messages::capacity_exhausted(&[occupant], true);
            failure.next = crate::wire::Next::ContactSupport;
            Err(failure.into())
        }
    }
}

fn is_member(text: &str) -> bool {
    text.len() == 64
        && text
            .bytes()
            .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
}

/// Ordinal 0, then each grant, in order, once each.
fn candidates(grants: &[u16]) -> Vec<u16> {
    let mut all = vec![0];
    all.extend(grants.iter().copied().filter(|g| *g > 0));
    all.sort_unstable();
    all.dedup();
    all
}

async fn occupant(env: Env<'_>, slot: &Slot, vm: Ident) -> Occupant {
    let ordinal = u32::from(slot.ordinal);
    let member = slot.member.as_deref().map(short);
    let launching = slot.launch.is_some_and(|(_, state)| {
        matches!(
            state,
            LaunchState::Running | LaunchState::Pending | LaunchState::ReadyServer
        )
    });
    let by = match member {
        Some(member) if launching => Occupier::Launching { member },
        Some(member) => Occupier::Member {
            member,
            state: machine_state(env, &slot.machine).await,
        },
        None => Occupier::Unassigned {
            state: machine_state(env, &slot.machine).await,
        },
    };
    Occupant { ordinal, vm, by }
}

/// A member's 64-hex id, shortened for a message.
fn short(member: &str) -> Ident {
    Ident::parse_or(member.get(..12).unwrap_or(member), "member")
}

/// How the provider reports `name`, read only; unknown when it cannot say.
async fn machine_state(env: Env<'_>, name: &str) -> MachineState {
    match timed(ProviderOp::GetVm, CALL_SECS, env.provider.get(name)).await {
        Ok(Some(vm)) => match vm.status {
            VmStatus::Running => MachineState::Running,
            VmStatus::Stopped => MachineState::Sleeping,
            VmStatus::Starting => MachineState::Starting,
            VmStatus::Other => MachineState::Unknown,
        },
        Ok(None) | Err(_) => MachineState::Unknown,
    }
}

async fn record(
    env: Env<'_>,
    caller: &Caller,
    start: &StartRequest,
    release: Release,
    ordinal: u16,
    machine: String,
) -> Result<Launch, Failed> {
    let launch = Launch {
        id: uuid::Builder::from_random_bytes(first16(env.entropy.bytes32())).into_uuid(),
        key: start.idempotency_key.clone(),
        member: start.agent.clone(),
        install: start.install.clone(),
        ordinal,
        machine,
        generation: hex::encode(env.entropy.bytes32()),
        node_token_hash: start.node_token_hash,
        instance: None,
        phase: Phase::Create,
        state: LaunchState::Running,
        lease: None,
        body: Body {
            release,
            user: caller.user.clone(),
            owner: caller.owner.clone(),
            plan: start.plan,
            created_ms: None,
            woke_ms: None,
            unanswered: 0,
            labels: std::collections::BTreeMap::new(),
            domain: None,
            plan_templates: Vec::new(),
            claimed: None,
            secured: Secured::default(),
            failure: None,
            cleanup: crate::record::Cleanup::default(),
        },
    };
    match env.store.reserve(&launch).await? {
        Reserved::Created(launch) | Reserved::Existing(launch) => Ok(launch),
        Reserved::SlotTaken => Err(messages::slot_contended().into()),
    }
}

fn first16(bytes: [u8; 32]) -> [u8; 16] {
    let mut first = [0; 16];
    first.copy_from_slice(&bytes[..16]);
    first
}

#[cfg(test)]
mod tests;
