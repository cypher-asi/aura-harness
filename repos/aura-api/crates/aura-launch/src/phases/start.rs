//! A retry can recover its own attempt. A member match alone never
//! authorizes adopting a different machine or acting on a live launch.

use super::authorize::{authorize, Caller};
use super::preflight::{preflight, Prerequisites};
use super::reserve::reserve;
use super::run::sweep_one;
use super::{lifecycle, sweep, vm_ident, Env, Failed, HARD_LIMIT_MS};
use crate::record::Launch;
use crate::wire::messages::{self, MachineState, RequestField};
use crate::wire::{Ident, LaunchState, LaunchView, Phase, StartRequest};
use std::time::Duration;

/// Authorize, preflight and reserve a launch, or find a matching retry.
/// The client advances it next.
///
/// # Errors
/// Invalid or conflicting intent, authorization, provider or store failure.
/// Retry an unanswered reservation with the same key and token hash.
pub async fn start(
    env: Env<'_>,
    caller: &Caller,
    prerequisites: &Prerequisites,
    request: &StartRequest,
) -> Result<LaunchView, Failed> {
    request.validate().map_err(messages::request_invalid)?;
    authorize(caller)?;
    // Bound the whole request, including sweeps and legacy slot reads.
    let budget = Duration::from_millis(HARD_LIMIT_MS.unsigned_abs());
    tokio::time::timeout(budget, begin(env, caller, prerequisites, request))
        .await
        .map_err(|_| messages::record_unavailable(Phase::Reserve))?
}

async fn begin(
    env: Env<'_>,
    caller: &Caller,
    prerequisites: &Prerequisites,
    request: &StartRequest,
) -> Result<LaunchView, Failed> {
    // Concurrent retries share a key but must never share a lease owner.
    let owner = hex::encode(env.entropy.bytes32());
    if let Some(found) = env
        .store
        .find(&request.idempotency_key, &request.agent)
        .await?
    {
        if !closed(env, &found, request, &owner).await? {
            return checked_start(&found, request);
        }
    } else if let Err(error) = sweep(env, &request.agent, &owner).await {
        tracing::warn!(target: "aura_api::launch", ?error, "sweep");
    }
    let primary = Ident::parse_or(&caller.machine_base, "this-machine");
    let release = preflight(env, prerequisites, &primary).await?;
    let launch = reserve(env, caller, request, release).await?;
    checked_start(&launch, request)
}

// A restarted client can lose the token of an unfinished launch. Without
// this path a single-member tenant would need another member to sweep it.
// Preserve every matching retry, every published VM and every live lease.
async fn closed(
    env: Env<'_>,
    found: &Launch,
    request: &StartRequest,
    owner: &str,
) -> Result<bool, Failed> {
    if found.key == request.idempotency_key || found.member != request.agent {
        return Ok(false);
    }
    if lifecycle::placed(found) {
        return lifecycle::close_if_released(env, found, owner).await;
    }
    if found.node_token_hash == request.node_token_hash || found.phase == Phase::Wake {
        return Ok(false);
    }
    // This launch has already failed or been cancelled. A fresh attempt
    // need not wait for the abandonment cutoff to finish its teardown.
    if found.state == LaunchState::CleanupPending && found.phase == Phase::Cleanup {
        return super::run::finish_cleanup(env, found.id, owner).await;
    }
    let before = env.clock.now_ms() - sweep::ABANDONED_MS;
    if !sweep_one(env, found.id, owner, before).await? {
        return Ok(false);
    }
    Ok(super::view(env, found.id).await?.state == LaunchState::Failed)
}

// Both the lookup and the atomic reservation can return a racing launch.
fn checked_start(launch: &Launch, request: &StartRequest) -> Result<LaunchView, Failed> {
    if launch.member != request.agent {
        return Err(messages::request_invalid(RequestField::IdempotencyKey).into());
    }
    if launch.key != request.idempotency_key && launch.node_token_hash != request.node_token_hash {
        let state = match launch.state {
            LaunchState::Sleeping => MachineState::Sleeping,
            LaunchState::Ready | LaunchState::ReadyServer => MachineState::Running,
            _ => {
                // A previous attempt by this same member is distinct from
                // another member winning the ordinal in reserve().
                let mut failure = messages::slot_contended().for_launch(launch.id);
                failure.message =
                    "An earlier launch of this agent still holds its cloud reservation.".into();
                return Err(failure.into());
            }
        };
        return Err(messages::member_already_placed(None, &vm_ident(launch), state).into());
    }
    if launch.install != request.install || launch.body.plan != request.plan {
        return Err(messages::request_invalid(RequestField::IdempotencyKey).into());
    }
    if launch.node_token_hash != request.node_token_hash {
        return Err(messages::node_token_mismatch().into());
    }
    Ok(launch.view(None))
}
