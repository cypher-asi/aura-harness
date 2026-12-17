//! Phase 6, node: the node answers `/health` on the machine.
//!
//! Looks first: a node that answers is not started again. Otherwise the
//! start script runs, checking the binary against the pinned release.

use super::{done, provider_failure, retry_or_fail, timed, vm_ident, Env, Step};
use crate::record::Launch;
use crate::wire::messages::{self, ProviderOp};
use crate::wire::{Ident, Phase};

const HEALTH_SECS: u32 = 3;
const START_SECS: u32 = 20;

pub(crate) async fn node(env: Env<'_>, launch: Launch) -> Step {
    let vm = vm_ident(&launch);
    let Some(instance) = launch.instance.clone() else {
        return done(launch, Phase::Create);
    };
    let fail = |e| provider_failure(Phase::Node, e, &vm);
    match timed(
        ProviderOp::Exec,
        HEALTH_SECS,
        env.provider.node_health(&instance),
    )
    .await
    {
        Ok(true) => return done(launch, Phase::Plans),
        Ok(false) => {}
        Err(error) => return retry_or_fail(launch, error, fail),
    }
    let sha256 = launch.body.release.sha256.clone();
    let started = match timed(
        ProviderOp::Exec,
        START_SECS,
        env.provider.start_node(&instance, &sha256),
    )
    .await
    {
        Ok(started) => started,
        Err(error) => return retry_or_fail(launch, error, fail),
    };
    if started.release_mismatch {
        let build = Ident::parse_or(&launch.body.release.build, "pinned-release");
        return Step::Fail(launch, messages::release_mismatch(&vm, &build));
    }
    if started.exit_code != Some(0) {
        return Step::Fail(
            launch,
            messages::node_start_failed(&vm, started.exit_code, &started.log),
        );
    }
    done(launch, Phase::Plans)
}

#[cfg(test)]
mod tests;
