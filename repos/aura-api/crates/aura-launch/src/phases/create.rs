//! Phase 4, create (or reuse): the machine of this launch's generation.
//!
//! Looks first: a machine of the name with this generation was made by an
//! earlier run whose reply was lost, and is adopted. Any other machine of
//! the name is a conflict and is not touched. Only an absent name is
//! created, so a lost create reply never makes a second machine.

use super::{done, provider_failure, retry_or_fail, timed, vm_ident, Env, Inputs, Step};
use crate::provider::{VmSpec, GENERATION};
use crate::record::Launch;
use crate::wire::messages::{self, ProviderOp};
use crate::wire::{LaunchFailure, Phase};
use std::collections::BTreeMap;

const GET_SECS: u32 = 5;
const CREATE_SECS: u32 = 30;

pub(crate) async fn create(env: Env<'_>, inputs: Inputs<'_>, mut launch: Launch) -> Step {
    let vm = vm_ident(&launch);
    launch.body.created_ms.get_or_insert(env.clock.now_ms());
    match timed(
        ProviderOp::GetVm,
        GET_SECS,
        env.provider.get(&launch.machine),
    )
    .await
    {
        Err(error) => {
            return retry_or_fail(launch, error, |e| provider_failure(Phase::Create, e, &vm))
        }
        Ok(Some(found)) if found.is_generation(&launch.generation) => {
            launch.instance = Some(found.instance);
            launch.body.labels = found.labels;
            return done(launch, Phase::Boot);
        }
        Ok(Some(_)) => return Step::Fail(launch, messages::slot_conflict(Phase::Create, &vm)),
        Ok(None) => {}
    }
    let spec = match spec(env, inputs, &launch) {
        Ok(spec) => spec,
        Err(failure) => return Step::Fail(launch, failure),
    };
    match timed(
        ProviderOp::CreateVm,
        CREATE_SECS,
        env.provider.create(&spec),
    )
    .await
    {
        Ok(made) => {
            launch.instance = Some(made.instance);
            launch.body.labels = made.labels;
            done(launch, Phase::Boot)
        }
        // An unanswered create is looked up by name on the next advance.
        Err(error) => retry_or_fail(launch, error, |e| provider_failure(Phase::Create, e, &vm)),
    }
}

/// The machine to make: the labels the old `/vms` path checks too, so it
/// sees, wakes and destroys what a launch makes.
fn spec(env: Env<'_>, inputs: Inputs<'_>, launch: &Launch) -> Result<VmSpec, LaunchFailure> {
    let body = &launch.body;
    let mut labels = BTreeMap::from([
        ("aura.user", body.user.as_str()),
        ("aura.role", "agent"),
        ("aura.managed", "image-v1"),
        ("aura.owner", body.owner.as_str()),
        ("aura.install", launch.install.as_str()),
        ("aura.agent", launch.member.as_str()),
        ("aura.release", body.release.sha256.as_str()),
        ("aura.build", body.release.build.as_str()),
        ("aura.commit", body.release.commit.as_str()),
        (GENERATION, launch.generation.as_str()),
    ])
    .into_iter()
    .map(|(key, value)| (key.to_owned(), value.to_owned()))
    .collect::<BTreeMap<_, _>>();
    labels.extend(
        env.provider
            .recovery_labels(&launch.generation, &launch.member),
    );
    if body.plan.is_some() {
        let plan = super::plans::access(inputs, launch)?;
        let bound = env
            .provider
            .plan_labels(&launch.generation, plan)
            .ok_or_else(|| super::plans::refused(launch, true))?;
        labels.extend(bound);
    }
    Ok(VmSpec {
        name: launch.machine.clone(),
        size: "2x8",
        labels,
        snapshot: body.release.snapshot.clone(),
    })
}

#[cfg(test)]
mod tests;
