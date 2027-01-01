//! Phase 7, plans: register the plan's secret and attach it to the
//! machine. No plan: skipped. The secret is upserted by name and attaching
//! an attached secret changes nothing, so a re-run is safe.

use super::{done, retry_or_fail, timed, Env, Inputs, Step};
use crate::record::Launch;
use crate::wire::messages::{self, ProviderOp};
use crate::wire::{Ident, LaunchFailure, Phase, PlanAccess, PlanChoice};

const ATTACH_SECS: u32 = 10;

pub(crate) async fn plans(env: Env<'_>, inputs: Inputs<'_>, mut launch: Launch) -> Step {
    if launch.body.plan.is_none() {
        return done(launch, Phase::Claim);
    }
    let Some(instance) = launch.instance.clone() else {
        return done(launch, Phase::Create);
    };
    let plan = match access(inputs, &launch) {
        Ok(plan) => plan,
        Err(failure) => return Step::Fail(launch, failure),
    };
    let attached = timed(
        ProviderOp::AttachSecret,
        ATTACH_SECS,
        env.provider
            .attach_plan(&instance, &launch.generation, plan),
    )
    .await;
    match attached {
        Ok(template) => {
            launch.body.plan_templates = vec![template];
            done(launch, Phase::Claim)
        }
        Err(error) => {
            let reconnect = matches!(
                error.fault,
                crate::provider::Fault::Refused(
                    messages::ProviderStatus::PermissionDenied
                        | messages::ProviderStatus::Unauthenticated
                        | messages::ProviderStatus::InvalidArgument
                )
            );
            let failure = refused(&launch, reconnect);
            retry_or_fail(launch, error, |_| failure)
        }
    }
}

/// The plan access the advance brought, for the plan the launch recorded.
///
/// # Errors
/// `PLAN_SETUP_FAILED` asking to reconnect when it is missing or for
/// another plan.
pub(crate) fn access<'a>(
    inputs: Inputs<'a>,
    launch: &Launch,
) -> Result<&'a PlanAccess, LaunchFailure> {
    match inputs.plan {
        Some(plan) if Some(plan.choice()) == launch.body.plan => Ok(plan),
        _ => Err(refused(launch, true)),
    }
}

/// `PLAN_SETUP_FAILED` for the launch's plan.
pub(crate) fn refused(launch: &Launch, reconnect: bool) -> LaunchFailure {
    let name = match launch.body.plan {
        Some(PlanChoice::Claude) => "Claude",
        Some(PlanChoice::Grok) => "Grok",
        Some(PlanChoice::Chatgpt) => "ChatGPT",
        None => "selected",
    };
    messages::plan_setup_failed(&Ident::parse_or(name, "selected"), reconnect)
}

#[cfg(test)]
mod tests;
