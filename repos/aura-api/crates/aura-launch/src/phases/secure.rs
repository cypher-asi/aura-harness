//! Phase 9, secure: pin the proxy port to the node, turn off the browser
//! challenge, retain the instance, and enroll recovery where configured.
//! Each setter is idempotent and each sub-step is recorded, so a re-run
//! does only what is left; enrollment is only ever for this launch's own
//! recorded instance, never a legacy machine or one found by label.

use super::{done, provider_failure, retry_or_fail, timed, vm_ident, Env, Inputs, Step};
use crate::provider::{Enrollment, Fault, ProviderError};
use crate::record::Launch;
use crate::wire::messages::{self, ProviderOp, SecureStep};
use crate::wire::{LaunchState, Phase};

const CALL_SECS: u32 = 5;

pub(crate) async fn secure(env: Env<'_>, inputs: Inputs<'_>, mut launch: Launch) -> Step {
    let Some(instance) = launch.instance.clone() else {
        return done(launch, Phase::Create);
    };
    for step in [
        SecureStep::PortPin,
        SecureStep::Challenge,
        SecureStep::Retain,
        SecureStep::RecoveryEnrollment,
    ] {
        if is_done(&launch, step) {
            continue;
        }
        match run(env, inputs, &launch, &instance, step).await {
            Ok(()) => mark(&mut launch, step),
            Err(error) => {
                let vm = vm_ident(&launch);
                return retry_or_fail(launch, error, |e| {
                    if e.is_unanswered() {
                        messages::secure_failed(&vm, step)
                    } else {
                        provider_failure(Phase::Secure, e, &vm)
                    }
                });
            }
        }
    }
    // The server phases are done; the client's register, sync and probe
    // come next.
    launch.phase = Phase::Register;
    launch.state = LaunchState::ReadyServer;
    launch.body.unanswered = 0;
    Step::Done(launch)
}

async fn run(
    env: Env<'_>,
    inputs: Inputs<'_>,
    launch: &Launch,
    instance: &str,
    step: SecureStep,
) -> Result<(), ProviderError> {
    let provider = env.provider;
    match step {
        SecureStep::PortPin => {
            timed(
                ProviderOp::SetProxyPort,
                CALL_SECS,
                provider.pin_port(instance),
            )
            .await
        }
        SecureStep::Challenge => {
            timed(
                ProviderOp::SetBrowserChallenge,
                CALL_SECS,
                provider.disable_challenge(instance),
            )
            .await
        }
        SecureStep::Retain => {
            timed(ProviderOp::RetainVm, CALL_SECS, provider.retain(instance)).await
        }
        SecureStep::RecoveryEnrollment => {
            let Some(node_token) = inputs.node_token.cloned() else {
                // Only an advance, which carries the token, reaches secure.
                return Err(ProviderError::new(
                    ProviderOp::EnrollRecovery,
                    Fault::Unreachable,
                ));
            };
            let enrollment = Enrollment {
                machine: launch.machine.clone(),
                generation: launch.generation.clone(),
                instance: instance.to_owned(),
                member: launch.member.clone(),
                install: launch.install.clone(),
                node_token,
            };
            timed(
                ProviderOp::EnrollRecovery,
                CALL_SECS,
                provider.enroll_recovery(&enrollment),
            )
            .await
        }
    }
}

const fn is_done(launch: &Launch, step: SecureStep) -> bool {
    let secured = &launch.body.secured;
    match step {
        SecureStep::PortPin => secured.port,
        SecureStep::Challenge => secured.challenge,
        SecureStep::Retain => secured.retain,
        SecureStep::RecoveryEnrollment => secured.recovery,
    }
}

fn mark(launch: &mut Launch, step: SecureStep) {
    let secured = &mut launch.body.secured;
    match step {
        SecureStep::PortPin => secured.port = true,
        SecureStep::Challenge => secured.challenge = true,
        SecureStep::Retain => secured.retain = true,
        SecureStep::RecoveryEnrollment => secured.recovery = true,
    }
    launch.body.unanswered = 0;
}

#[cfg(test)]
mod tests;
