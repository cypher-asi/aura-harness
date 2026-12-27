//! Phase 3, reserve: pick a free machine name and record the launch with
//! its `account_vms` row, in one transaction.
//!
//! Slot rule: a user has no fixed number of slots. Candidates are every
//! ordinal from 0 up, in order; the first free one is taken, so a name a
//! destroyed machine left is used again before a new one. An ordinal is
//! free only when it has no reservation and the provider has no machine
//! of its name. A provider machine without a reservation occupies its
//! ordinal, is reported and is never adopted (RUS1001's rule); the scan
//! moves past it. A member with a reservation gets no second one.

use super::authorize::Caller;
use super::run::Failed;
use super::{timed, Env};
use crate::provider::VmStatus;
use crate::record::{numbered, Body, Launch, Lease, Release, Secured, LAST_ORDINAL};
use crate::store::{Reserved, Slot};
use crate::wire::messages::{self, MachineState, Occupant, Occupier, ProviderOp};
use crate::wire::{Ident, LaunchState, Phase, StartRequest};
use futures_util::{stream::FuturesOrdered, StreamExt};
use std::collections::BTreeSet;

/// Seconds each read of a candidate's name may take.
const CALL_SECS: u32 = 5;

/// The most names one start passes because boxd holds them with no
/// reservation. Each costs a provider read; more than a few means leftovers
/// support should clear, not a reason to read boxd for the whole request.
/// Not a number of machines: reserved names are passed with no read.
pub(crate) const MAX_UNRESERVED: usize = 4;

/// The launch recorded for `start`, or why no machine can be placed.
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
        // A concurrent start may have committed during preflight. Return
        // that row through the same intent check as an atomic reserve race.
        if let Some(existing) = env.store.find(&start.idempotency_key, &start.agent).await? {
            return Ok(existing);
        }
        let state = machine_state(env, &slot.machine).await;
        let vm = Ident::parse_or(&slot.machine, "this-machine");
        return Err(messages::member_already_placed(None, &vm, state).into());
    }
    check_legacy(env, &slots, &start.agent).await?;
    let reserved: BTreeSet<u16> = slots.iter().map(|s| s.ordinal).collect();
    let mut occupied = Vec::new();
    for ordinal in (0..=LAST_ORDINAL).filter(|o| !reserved.contains(o)) {
        let name = numbered(&caller.machine_base, ordinal);
        let vm = Ident::parse_or(&name, "this-machine");
        match timed(ProviderOp::GetVm, CALL_SECS, env.provider.get(&name)).await {
            Ok(None) => return record(env, caller, start, release, ordinal, name).await,
            Ok(Some(_)) => occupied.push(Occupant {
                ordinal: u32::from(ordinal),
                vm,
                by: Occupier::ProviderOnly,
            }),
            Err(error) => return Err(super::provider_failure(Phase::Reserve, error, &vm).into()),
        }
        if occupied.len() >= MAX_UNRESERVED {
            break;
        }
    }
    Err(messages::capacity_exhausted(&occupied).into())
}

// A large account can have dozens of rows from before we recorded the
// member. Overlap read-only lookups within Start's request budget. Consume
// them in ordinal order, and never reserve until every check has passed.
async fn check_legacy(env: Env<'_>, slots: &[Slot], agent: &str) -> Result<(), Failed> {
    let mut checks = FuturesOrdered::new();
    for slot in slots.iter().filter(|s| s.member.is_none()) {
        checks.push_back(legacy_member(env, slot, agent));
        if checks.len() == 8 {
            if let Some(result) = checks.next().await {
                result?;
            }
        }
    }
    while let Some(result) = checks.next().await {
        result?;
    }
    Ok(())
}

/// A legacy row records no member: its machine's `aura.agent` label says
/// whose it is, read only and never adopted. The requesting member's own
/// legacy machine is "already placed"; one whose owner cannot be read
/// blocks placement, as a second machine for its member must not be made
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
            Err(messages::capacity_exhausted(&[occupant]).into())
        }
    }
}

fn is_member(text: &str) -> bool {
    text.len() == 64
        && text
            .bytes()
            .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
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
        // Held by no one, dated now: a sweep leaves a launch just started
        // alone until it has been idle for `sweep::ABANDONED_MS`. With no
        // fixed number of slots, other members' starts run beside it.
        lease: Some(Lease {
            owner: String::new(),
            until_ms: env.clock.now_ms(),
        }),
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
