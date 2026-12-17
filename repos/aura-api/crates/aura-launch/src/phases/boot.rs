//! Phase 5, boot: wait for the machine to run with its attested domain.
//!
//! A read-only poll: not yet running answers `pending` and the client
//! advances again. The deadline is 5 minutes from `create`, kept in the
//! record, so a slow boot is not cut short by one request's budget.

use super::{done, provider_failure, timed, vm_ident, Env, Step, RETRY_SECS};
use crate::provider::VmStatus;
use crate::record::Launch;
use crate::wire::messages::{self, MachineState, ProviderOp};
use crate::wire::Phase;

/// How long a machine may take to run, from `create`.
pub const BOOT_DEADLINE_SECS: u32 = 300;
const GET_SECS: u32 = 5;

pub(crate) async fn boot(env: Env<'_>, mut launch: Launch) -> Step {
    let vm = vm_ident(&launch);
    let Some(instance) = launch.instance.clone() else {
        // Nothing recorded to wait for: look again from `create`.
        return done(launch, Phase::Create);
    };
    let now = env.clock.now_ms();
    let deadline = launch.body.created_ms.unwrap_or(now) + i64::from(BOOT_DEADLINE_SECS) * 1000;
    let wait = |launch: Launch, last: MachineState| {
        if now >= deadline {
            Step::Fail(
                launch,
                messages::boot_timeout(&vm, last, BOOT_DEADLINE_SECS),
            )
        } else {
            Step::Wait(launch, RETRY_SECS)
        }
    };
    let found = match timed(
        ProviderOp::GetVm,
        GET_SECS,
        env.provider.get(&launch.machine),
    )
    .await
    {
        Ok(Some(found)) => found,
        Ok(None) => return wait(launch, MachineState::Unknown),
        Err(error) if error.is_unanswered() => return wait(launch, MachineState::Unknown),
        Err(error) => return Step::Fail(launch, provider_failure(Phase::Boot, error, &vm)),
    };
    if found.instance != instance || !found.is_generation(&launch.generation) {
        return Step::Fail(launch, messages::slot_conflict(Phase::Boot, &vm));
    }
    if found.status != VmStatus::Running || found.domain.is_empty() {
        let last = match found.status {
            VmStatus::Stopped => MachineState::Stopped,
            _ => MachineState::Starting,
        };
        return wait(launch, last);
    }
    if found.domain != format!("{}.boxd.sh", launch.machine) {
        return Step::Fail(launch, messages::slot_conflict(Phase::Boot, &vm));
    }
    launch.body.domain = Some(found.domain);
    done(launch, Phase::Node)
}

#[cfg(test)]
mod tests;
