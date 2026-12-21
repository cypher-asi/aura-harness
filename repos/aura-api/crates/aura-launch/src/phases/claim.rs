//! Phase 8, claim: hand the node its owner, token and plans, and check
//! its answer. The node overwrites a claim with identical values, so a
//! re-run before `secure` is harmless; a recorded claim is never re-run
//! by an advance. A ready machine's node is claimed again only by
//! [`super::lifecycle::reclaim`], asked for by its owner.

use super::{done, provider_failure, retry_or_fail, timed, vm_ident, Env, Inputs, Step};
use crate::provider::{NodeAnswer, NodeClaim};
use crate::record::Launch;
use crate::wire::messages::{self, ClaimField, ProviderOp};
use crate::wire::{NodeView, Phase};

pub(super) const CLAIM_SECS: u32 = 5;
/// What a claimed node must answer: its port and protocol.
const NODE_PORT: u16 = 8080;
const NODE_PROTOCOL: u32 = 2;

pub(crate) async fn claim(env: Env<'_>, inputs: Inputs<'_>, mut launch: Launch) -> Step {
    if launch.body.claimed.is_some() {
        return done(launch, Phase::Secure);
    }
    let vm = vm_ident(&launch);
    let (Some(instance), Some(domain)) = (launch.instance.clone(), launch.body.domain.clone())
    else {
        return done(launch, Phase::Boot);
    };
    let Some(token) = inputs.node_token else {
        return Step::Fail(launch, messages::node_token_mismatch());
    };
    let claim = NodeClaim {
        node_id: launch.machine.clone(),
        node_token: token.clone(),
        mesh_token: hex::encode(env.entropy.bytes32()),
        owner: launch.body.owner.clone(),
        public_url: format!("https://{domain}"),
        plans: launch.body.plan_templates.clone(),
    };
    let answer = match timed(
        ProviderOp::Exec,
        CLAIM_SECS,
        env.provider.claim(&instance, &claim),
    )
    .await
    {
        Ok(Some(answer)) => answer,
        Ok(None) => return Step::Fail(launch, messages::claim_rejected(&vm, ClaimField::Receipt)),
        Err(error) => {
            return retry_or_fail(launch, error, |e| {
                if e.is_unanswered() {
                    messages::node_unreachable(Phase::Claim, &vm)
                } else {
                    provider_failure(Phase::Claim, e, &vm)
                }
            })
        }
    };
    match checked(&answer, &launch) {
        Ok(view) => {
            launch.body.claimed = Some(view);
            done(launch, Phase::Secure)
        }
        Err(field) => Step::Fail(launch, messages::claim_rejected(&vm, field)),
    }
}

/// The answer as the client sees it, or the first field that differs from
/// what the launch expects. Only these fields are kept: never node output.
pub(super) fn checked(answer: &NodeAnswer, launch: &Launch) -> Result<NodeView, ClaimField> {
    let checks = [
        (answer.node_id == launch.machine, ClaimField::NodeId),
        (answer.build == launch.body.release.build, ClaimField::Build),
        (answer.port == NODE_PORT, ClaimField::Port),
        (answer.protocol == NODE_PROTOCOL, ClaimField::Protocol),
        (answer.sealed == 0, ClaimField::Sealed),
    ];
    if let Some((_, field)) = checks.iter().find(|(ok, _)| !ok) {
        return Err(*field);
    }
    let names = |list: &[String]| {
        list.len() <= 32
            && list
                .iter()
                .all(|name| crate::wire::Ident::parse(name).is_ok())
    };
    if !names(&answer.tools) {
        return Err(ClaimField::Tools);
    }
    if !names(&answer.features) {
        return Err(ClaimField::Features);
    }
    Ok(NodeView {
        node_id: launch.machine.clone(),
        build: launch.body.release.build.clone(),
        port: NODE_PORT,
        protocol: NODE_PROTOCOL,
        tools: answer.tools.clone(),
        features: answer.features.clone(),
    })
}

#[cfg(test)]
mod tests;
